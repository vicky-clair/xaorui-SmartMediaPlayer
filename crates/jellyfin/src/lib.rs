//! Jellyfin 媒体服务器独立适配器（ADR-0002，与 Emby/Plex 严格隔离）。
//! 采用标准 MediaBrowser Authorization 请求头与根路径 REST 接口，支持直通、封装、字幕与文件夹管理。

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION};
use serde::Deserialize;
use serde_json::json;
use smp_adapters::{
    build_safe_http_client, format_upstream_http_error, media_item_matches_tokens,
    search_requires_client_filter, split_search_tokens, upstream_search_terms,
    validate_upstream_segment_id, AuthCredentials, AuthResult, ImageKind, MediaListPage,
    MediaQuery, MediaServerAdapter, PlaybackReport, ResolvedUpstreamStream,
};
use smp_core::{
    redact_text_secrets, validate_server_url, AdapterCapabilities, AppError, AppResult,
    AudioStream, Library, MediaItem, MediaItemType, MediaServerType, MediaSortBy, MediaSource,
    MediaStream, ServerConnection, ServerInfo, ServerUser, SortOrder, StreamKind, SubtitleStream,
    UpdateMediaItemMetadata, VideoStream,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{RwLock, Semaphore};
use tracing::warn;
use uuid::Uuid;

const TICKS_PER_SECOND: f64 = 10_000_000.0;
const LIBRARIES_CACHE_TTL: Duration = Duration::from_secs(60);
type LibrariesCache = Arc<RwLock<HashMap<Uuid, (Instant, Vec<Library>)>>>;

#[derive(Clone)]
pub struct JellyfinAdapter {
    http: reqwest::Client,
    /// 限制对同一 Jellyfin 实例的高开销列表并发查询数（上限 2），
    /// 避免首页 4 路并发与大库 SQLite 锁竞争叠加导致群晖/NAS 端超时。
    query_semaphore: Arc<Semaphore>,
    /// 媒体库列表短时缓存（60s），避免侧边栏与首页高频重复打查询。
    libraries_cache: LibrariesCache,
}

impl JellyfinAdapter {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            // 超大媒体库（如 8 万+ 条目）在冷启动或按时长排序时可能需要 20s+，放宽至 45s
            http: build_safe_http_client(45)?,
            query_semaphore: Arc::new(Semaphore::new(2)),
            libraries_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    fn auth_header(client_id: &str, token: Option<&str>) -> String {
        match token {
            Some(tok) if !tok.is_empty() => format!(
                "MediaBrowser Client=\"SmartMediaPlayer\", Device=\"Web\", DeviceId=\"{client_id}\", Version=\"0.1.0\", Token=\"{tok}\""
            ),
            _ => format!(
                "MediaBrowser Client=\"SmartMediaPlayer\", Device=\"Web\", DeviceId=\"{client_id}\", Version=\"0.1.0\""
            ),
        }
    }

    fn headers_for(&self, conn: &ServerConnection) -> AppResult<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        let auth_val = Self::auth_header(&conn.client_id, Some(&conn.access_token));
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&auth_val)
                .map_err(|_| AppError::Internal("invalid jellyfin authorization header".into()))?,
        );
        headers.insert(
            "X-MediaBrowser-Token",
            HeaderValue::from_str(&conn.access_token)
                .map_err(|_| AppError::Unauthorized("invalid jellyfin access token".into()))?,
        );
        Ok(headers)
    }

    fn endpoint(base_url: &str, path: &str) -> AppResult<String> {
        let url = validate_server_url(base_url)?;
        let base = url.as_str().trim_end_matches('/');
        Ok(format!("{base}{path}"))
    }

    fn resolve_user_id<'a>(&self, conn: &'a ServerConnection) -> AppResult<&'a str> {
        conn.server
            .user_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| AppError::BadRequest("jellyfin server connection has no user_id".into()))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinPublicInfo {
    id: Option<String>,
    server_name: Option<String>,
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinAuthResponse {
    access_token: String,
    server_id: Option<String>,
    user: Option<JellyfinUserDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinUserDto {
    id: String,
    name: String,
    policy: Option<JellyfinUserPolicy>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinUserPolicy {
    is_administrator: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinItemsResponse {
    items: Vec<JellyfinItemDto>,
    total_record_count: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinItemDto {
    id: String,
    name: Option<String>,
    original_title: Option<String>,
    #[serde(rename = "Type")]
    item_type: Option<String>,
    is_folder: Option<bool>,
    collection_type: Option<String>,
    overview: Option<String>,
    production_year: Option<i32>,
    community_rating: Option<f32>,
    run_time_ticks: Option<u64>,
    series_name: Option<String>,
    series_id: Option<String>,
    parent_index_number: Option<i32>,
    index_number: Option<i32>,
    genres: Option<Vec<String>>,
    child_count: Option<u64>,
    path: Option<String>,
    date_created: Option<String>,
    date_last_media_added: Option<String>,
    image_tags: Option<serde_json::Map<String, serde_json::Value>>,
    backdrop_image_tags: Option<Vec<String>>,
    user_data: Option<JellyfinUserDataDto>,
    media_sources: Option<Vec<JellyfinMediaSourceDto>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinUserDataDto {
    playback_position_ticks: Option<u64>,
    played: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinMediaSourceDto {
    id: String,
    name: Option<String>,
    container: Option<String>,
    size: Option<u64>,
    bitrate: Option<u64>,
    run_time_ticks: Option<u64>,
    supports_direct_play: Option<bool>,
    media_streams: Option<Vec<JellyfinMediaStreamDto>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct JellyfinMediaStreamDto {
    index: i32,
    #[serde(rename = "Type")]
    stream_type: Option<String>,
    codec: Option<String>,
    profile: Option<String>,
    language: Option<String>,
    display_title: Option<String>,
    title: Option<String>,
    is_default: Option<bool>,
    is_forced: Option<bool>,
    is_external: Option<bool>,
    width: Option<u32>,
    height: Option<u32>,
    real_frame_rate: Option<f32>,
    average_frame_rate: Option<f32>,
    bit_rate: Option<u64>,
    bit_depth: Option<u8>,
    channels: Option<u32>,
    sample_rate: Option<u32>,
    color_space: Option<String>,
    color_transfer: Option<String>,
    video_range: Option<String>,
    delivery_url: Option<String>,
}

fn map_jellyfin_item(server_id: Uuid, dto: JellyfinItemDto) -> MediaItem {
    let item_type = match dto.item_type.as_deref().unwrap_or("") {
        "Movie" => MediaItemType::Movie,
        "Series" => MediaItemType::Series,
        "Season" => MediaItemType::Season,
        "Episode" => MediaItemType::Episode,
        "Video" | "MusicVideo" => MediaItemType::Video,
        "Folder" | "CollectionFolder" | "UserView" | "BoxSet" => MediaItemType::Folder,
        _ if dto.is_folder.unwrap_or(false) => MediaItemType::Folder,
        _ => MediaItemType::Other,
    };

    let has_poster = dto
        .image_tags
        .as_ref()
        .map(|m| m.contains_key("Primary"))
        .unwrap_or(false);
    let has_backdrop = dto
        .backdrop_image_tags
        .as_ref()
        .map(|v| !v.is_empty())
        .unwrap_or(false);

    let resume_position_secs = dto
        .user_data
        .as_ref()
        .and_then(|u| u.playback_position_ticks)
        .filter(|&t| t > 0)
        .map(|t| t as f64 / TICKS_PER_SECOND);

    let watched = dto
        .user_data
        .as_ref()
        .and_then(|u| u.played)
        .unwrap_or(false);

    let media_sources = dto
        .media_sources
        .unwrap_or_default()
        .into_iter()
        .map(map_jellyfin_source)
        .collect();

    let date_added = dto
        .date_created
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc));
    let date_modified = dto
        .date_last_media_added
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc))
        .or(date_added);

    MediaItem {
        server_id,
        server_type: MediaServerType::Jellyfin,
        external_id: dto.id,
        title: dto.name.unwrap_or_else(|| "Untitled".into()),
        original_title: dto.original_title,
        item_type,
        overview: dto.overview,
        year: dto.production_year,
        rating: dto.community_rating,
        runtime_secs: dto.run_time_ticks.map(|t| t as f64 / TICKS_PER_SECOND),
        resume_position_secs,
        watched,
        series_name: dto.series_name,
        series_id: dto.series_id,
        season_number: dto.parent_index_number,
        episode_number: dto.index_number,
        genres: dto.genres.unwrap_or_default(),
        has_poster,
        has_backdrop,
        file_path: dto.path,
        date_added,
        date_modified,
        media_sources,
    }
}

fn map_jellyfin_source(dto: JellyfinMediaSourceDto) -> MediaSource {
    let mut streams = Vec::new();
    let mut video_streams = Vec::new();
    let mut audio_streams = Vec::new();
    let mut subtitle_streams = Vec::new();

    for st in dto.media_streams.unwrap_or_default() {
        let codec = st
            .codec
            .unwrap_or_else(|| "unknown".into())
            .to_ascii_lowercase();
        let title = st.display_title.or(st.title);
        let is_default = st.is_default.unwrap_or(false);
        let is_forced = st.is_forced.unwrap_or(false);
        let kind = match st.stream_type.as_deref().unwrap_or("") {
            "Video" => StreamKind::Video,
            "Audio" => StreamKind::Audio,
            "Subtitle" => StreamKind::Subtitle,
            "Attachment" => StreamKind::Attachment,
            _ => StreamKind::Other,
        };

        streams.push(MediaStream {
            index: st.index,
            kind,
            codec: codec.clone(),
            language: st.language.clone(),
            title: title.clone(),
            is_default,
            is_forced,
        });

        match kind {
            StreamKind::Video => {
                let is_hdr = st
                    .video_range
                    .as_deref()
                    .map(|r| {
                        let u = r.to_ascii_uppercase();
                        u.contains("HDR") || u.contains("DOVI")
                    })
                    .unwrap_or(false)
                    || matches!(
                        st.color_transfer.as_deref(),
                        Some("smpte2084") | Some("arib-std-b67")
                    );
                video_streams.push(VideoStream {
                    index: st.index,
                    codec,
                    profile: st.profile,
                    width: st.width.unwrap_or(0),
                    height: st.height.unwrap_or(0),
                    frame_rate: st.real_frame_rate.or(st.average_frame_rate),
                    bitrate_bps: st.bit_rate,
                    bit_depth: st.bit_depth,
                    color_space: st.color_space,
                    color_transfer: st.color_transfer,
                    is_hdr,
                    is_default,
                });
            }
            StreamKind::Audio => {
                audio_streams.push(AudioStream {
                    index: st.index,
                    codec,
                    channels: st.channels,
                    sample_rate: st.sample_rate,
                    bitrate_bps: st.bit_rate,
                    language: st.language,
                    title,
                    is_default,
                });
            }
            StreamKind::Subtitle => {
                let is_text_based = SubtitleStream::codec_is_text_based(&codec);
                subtitle_streams.push(SubtitleStream {
                    index: st.index,
                    codec,
                    language: st.language,
                    title,
                    is_default,
                    is_forced,
                    is_external: st.is_external.unwrap_or(false),
                    is_text_based,
                    external_path: st.delivery_url,
                });
            }
            _ => {}
        }
    }

    MediaSource {
        external_id: dto.id,
        name: dto.name,
        container: dto
            .container
            .unwrap_or_else(|| "mp4".into())
            .to_ascii_lowercase(),
        size_bytes: dto.size,
        bitrate_bps: dto.bitrate,
        duration_secs: dto.run_time_ticks.map(|t| t as f64 / TICKS_PER_SECOND),
        supports_direct_play: dto.supports_direct_play.unwrap_or(true),
        streams,
        video_streams,
        audio_streams,
        subtitle_streams,
        direct_stream_path: None,
    }
}

#[async_trait]
impl MediaServerAdapter for JellyfinAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            supports_username_password_auth: true,
            supports_api_key_auth: true,
            supports_pin_auth: false,
            supports_progress_reporting: true,
            supports_direct_stream: true,
            supports_external_subtitles: true,
            supports_folder_browsing: true,
            supports_item_edit: true,
            supports_item_delete: true,
        }
    }

    async fn validate_connection(&self, base_url: &str) -> AppResult<ServerInfo> {
        let url = Self::endpoint(base_url, "/System/Info/Public")?;
        let resp = self
            .http
            .get(&url)
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to reach Jellyfin server: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin server returned HTTP {}",
                resp.status()
            )));
        }
        let info: JellyfinPublicInfo = resp.json().await.map_err(|e| {
            AppError::Upstream(format!("invalid Jellyfin public info response: {e}"))
        })?;

        Ok(ServerInfo {
            external_id: info.id.unwrap_or_else(|| "jellyfin-unknown".into()),
            name: info.server_name.unwrap_or_else(|| "Jellyfin Server".into()),
            version: info.version.unwrap_or_else(|| "unknown".into()),
            server_type: MediaServerType::Jellyfin,
        })
    }

    async fn authenticate(
        &self,
        base_url: &str,
        client_id: &str,
        creds: &AuthCredentials,
    ) -> AppResult<AuthResult> {
        let server_info = self.validate_connection(base_url).await?;

        if let Some(api_key) = creds.api_key.as_deref().filter(|s| !s.is_empty()) {
            let users_url = Self::endpoint(base_url, "/Users")?;
            let resp = self
                .http
                .get(&users_url)
                .header(AUTHORIZATION, Self::auth_header(client_id, Some(api_key)))
                .header("X-MediaBrowser-Token", api_key)
                .header(ACCEPT, "application/json")
                .send()
                .await
                .map_err(|e| {
                    AppError::Upstream(format!("Jellyfin API key validation failed: {e}"))
                })?;

            if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
                return Err(AppError::Unauthorized("invalid Jellyfin API key".into()));
            }
            if !resp.status().is_success() {
                return Err(AppError::Upstream(format!(
                    "Jellyfin returned HTTP {} validating API key",
                    resp.status()
                )));
            }
            let users: Vec<JellyfinUserDto> = resp.json().await.unwrap_or_default();
            let chosen = creds
                .username
                .as_deref()
                .and_then(|uname| users.iter().find(|u| u.name.eq_ignore_ascii_case(uname)))
                .or_else(|| users.first())
                .map(|u| ServerUser {
                    external_id: u.id.clone(),
                    username: u.name.clone(),
                    is_admin: u
                        .policy
                        .as_ref()
                        .and_then(|p| p.is_administrator)
                        .unwrap_or(false),
                });

            return Ok(AuthResult {
                access_token: api_key.to_string(),
                user: chosen,
                server_info,
            });
        }

        let username = creds
            .username
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::BadRequest("Jellyfin username or API key is required".into())
            })?;
        let password = creds.password.as_deref().unwrap_or("");

        let url = Self::endpoint(base_url, "/Users/AuthenticateByName")?;
        let resp = self
            .http
            .post(&url)
            .header(AUTHORIZATION, Self::auth_header(client_id, None))
            .header(ACCEPT, "application/json")
            .json(&json!({
                "Username": username,
                "Pw": password,
            }))
            .send()
            .await
            .map_err(|e| {
                AppError::Upstream(format!("Jellyfin authentication request failed: {e}"))
            })?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized(
                "invalid Jellyfin username or password".into(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin authentication returned HTTP {}",
                resp.status()
            )));
        }

        let body: JellyfinAuthResponse = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Jellyfin auth payload: {e}")))?;

        let user = body.user.map(|u| ServerUser {
            external_id: u.id,
            username: u.name,
            is_admin: u
                .policy
                .as_ref()
                .and_then(|p| p.is_administrator)
                .unwrap_or(false),
        });

        let mut info = server_info;
        if let Some(sid) = body.server_id {
            info.external_id = sid;
        }

        Ok(AuthResult {
            access_token: body.access_token,
            user,
            server_info: info,
        })
    }

    async fn get_server_info(&self, conn: &ServerConnection) -> AppResult<ServerInfo> {
        self.validate_connection(&conn.server.base_url).await
    }

    async fn get_current_user(&self, conn: &ServerConnection) -> AppResult<Option<ServerUser>> {
        let Some(uid) = conn.server.user_id.as_deref() else {
            return Ok(None);
        };
        let url = Self::endpoint(&conn.server.base_url, &format!("/Users/{uid}"))?;
        let resp = self
            .http
            .get(&url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Jellyfin user lookup failed: {e}")))?;
        if !resp.status().is_success() {
            return Ok(None);
        }
        let dto: JellyfinUserDto = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Jellyfin user dto: {e}")))?;
        Ok(Some(ServerUser {
            external_id: dto.id,
            username: dto.name,
            is_admin: dto
                .policy
                .as_ref()
                .and_then(|p| p.is_administrator)
                .unwrap_or(false),
        }))
    }

    async fn list_libraries(&self, conn: &ServerConnection) -> AppResult<Vec<Library>> {
        {
            let guard = self.libraries_cache.read().await;
            if let Some((ts, cached)) = guard.get(&conn.server.id) {
                if ts.elapsed() < LIBRARIES_CACHE_TTL {
                    return Ok(cached.clone());
                }
            }
        }
        let uid = self.resolve_user_id(conn)?;
        let url = Self::endpoint(&conn.server.base_url, &format!("/Users/{uid}/Views"))?;
        let resp = self
            .http
            .get(&url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| format_upstream_http_error("Jellyfin", "获取媒体库列表", &e))?;

        if resp.status().as_u16() == 401 {
            return Err(AppError::Unauthorized(
                "Jellyfin token expired or rejected".into(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin Views returned HTTP {}",
                resp.status()
            )));
        }

        let body: JellyfinItemsResponse = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Jellyfin Views payload: {e}")))?;

        let libs: Vec<Library> = body
            .items
            .into_iter()
            .map(|dto| Library {
                server_id: conn.server.id,
                server_type: MediaServerType::Jellyfin,
                external_id: dto.id,
                name: dto.name.unwrap_or_else(|| "Library".into()),
                collection_type: dto.collection_type.unwrap_or_else(|| "mixed".into()),
                item_count: dto.child_count,
                has_image: dto
                    .image_tags
                    .as_ref()
                    .map(|m| m.contains_key("Primary"))
                    .unwrap_or(false),
            })
            .collect();

        {
            let mut guard = self.libraries_cache.write().await;
            guard.insert(conn.server.id, (Instant::now(), libs.clone()));
        }
        Ok(libs)
    }

    async fn list_media_items(
        &self,
        conn: &ServerConnection,
        query: &MediaQuery,
    ) -> AppResult<MediaListPage> {
        let _permit = self
            .query_semaphore
            .acquire()
            .await
            .map_err(|_| AppError::Internal("jellyfin query semaphore closed".into()))?;
        let uid = self.resolve_user_id(conn)?;
        let requested_limit = if query.limit == 0 {
            48
        } else {
            query.limit.min(200)
        };
        let search_tokens = query
            .search
            .as_deref()
            .map(split_search_tokens)
            .unwrap_or_default();
        let has_search = !search_tokens.is_empty();
        let is_multi_token = search_requires_client_filter(&search_tokens);
        // 非文件夹模式的超大递归平铺列表免全表 COUNT(*)，改用 limit+1 探测是否还有下一页，大幅减轻 NAS SQLite 压力
        let skip_total_count = !query.folder_mode && !is_multi_token && !query.resume_only;
        let path = if query.resume_only {
            format!("/Users/{uid}/Items/Resume")
        } else {
            format!("/Users/{uid}/Items")
        };

        let base_url = Self::endpoint(&conn.server.base_url, &path)?;
        let (primary_term, fallback_term) = upstream_search_terms(&search_tokens);
        let build_page_url = |start: u32,
                              limit: u32,
                              enable_total: bool,
                              search_term: &str|
         -> AppResult<url::Url> {
            let mut url =
                url::Url::parse(&base_url).map_err(|e| AppError::Internal(e.to_string()))?;
            let mut pairs = url.query_pairs_mut();
            // 列表页仅拉取卡片与搜索所需的轻量字段，移除沉重的 MediaSources/Overview/Genres 大表关联，
            // 显著加速超大媒体库（8万+ 条目）翻页与排序；打开详情或起播时再由 get_media_item 按单条拉取完整流信息。
            pairs.append_pair(
                "Fields",
                "PrimaryImageAspectRatio,UserData,Path,DateCreated",
            );
            pairs.append_pair(
                "EnableTotalRecordCount",
                if enable_total { "true" } else { "false" },
            );
            pairs.append_pair("StartIndex", &start.to_string());
            pairs.append_pair("Limit", &limit.to_string());
            if !query.resume_only {
                if let Some(parent) = query.parent_id.as_deref().or(query.library_id.as_deref()) {
                    pairs.append_pair("ParentId", validate_upstream_segment_id(parent)?);
                }
                let sort_field = match query.sort_by {
                    Some(MediaSortBy::DateAdded) => "DateCreated,SortName",
                    Some(MediaSortBy::DateModified) => "DateLastContentAdded,DateCreated,SortName",
                    Some(MediaSortBy::ReleaseDate) => "ProductionYear,PremiereDate,SortName",
                    Some(MediaSortBy::Rating) => "CommunityRating,SortName",
                    Some(MediaSortBy::Runtime) => "Runtime,SortName",
                    Some(MediaSortBy::Title) => "SortName",
                    None if query.latest_only => "DateCreated,SortName",
                    None => "SortName",
                };
                let sort_order = match query.sort_order {
                    Some(SortOrder::Asc) => "Ascending",
                    Some(SortOrder::Desc) => "Descending",
                    None if query.latest_only => "Descending",
                    None => "Ascending",
                };
                if query.folder_mode && !has_search {
                    // 文件夹原貌视图：Recursive=false 且不限 IncludeItemTypes，完整返回子目录与未刮削视频
                    pairs.append_pair("Recursive", "false");
                    pairs.append_pair("SortBy", &format!("IsFolder,{sort_field}"));
                    pairs.append_pair("SortOrder", sort_order);
                } else {
                    if query.parent_id.is_none() || has_search {
                        pairs.append_pair("Recursive", "true");
                        if has_search {
                            pairs.append_pair(
                                "IncludeItemTypes",
                                "Movie,Series,Video,Episode,Folder",
                            );
                        } else {
                            pairs.append_pair("IncludeItemTypes", "Movie,Series,Video,Episode");
                        }
                    }
                    pairs.append_pair("SortBy", sort_field);
                    pairs.append_pair("SortOrder", sort_order);
                }
            }
            if has_search && !search_term.is_empty() {
                pairs.append_pair("SearchTerm", search_term);
            }
            drop(pairs);
            Ok(url)
        };

        if is_multi_token {
            const BATCH_SIZE: u32 = 200;
            const MAX_BATCHES: u32 = 5;
            let needed = query.start_index as usize + requested_limit as usize + 1;
            let mut matched: Vec<MediaItem> = Vec::new();
            let mut exhausted = false;

            for batch in 0..MAX_BATCHES {
                let url = build_page_url(batch * BATCH_SIZE, BATCH_SIZE, false, &primary_term)?;
                let resp = self
                    .http
                    .get(url)
                    .headers(self.headers_for(conn)?)
                    .send()
                    .await
                    .map_err(|e| format_upstream_http_error("Jellyfin", "查询媒体列表", &e))?;
                if !resp.status().is_success() {
                    return Err(AppError::Upstream(format!(
                        "Jellyfin Items returned HTTP {}",
                        resp.status()
                    )));
                }
                let body: JellyfinItemsResponse = resp.json().await.map_err(|e| {
                    AppError::Upstream(format!("invalid Jellyfin Items payload: {e}"))
                })?;
                let fetched_len = body.items.len();
                for dto in body.items {
                    let it = map_jellyfin_item(conn.server.id, dto);
                    if media_item_matches_tokens(&it, &search_tokens) {
                        matched.push(it);
                    }
                }
                if fetched_len < BATCH_SIZE as usize {
                    exhausted = true;
                    break;
                }
                if matched.len() >= needed {
                    break;
                }
            }

            let total = if exhausted {
                matched.len() as u64
            } else {
                (matched.len() as u64).max(query.start_index as u64 + requested_limit as u64 + 1)
            };
            let page_items = matched
                .into_iter()
                .skip(query.start_index as usize)
                .take(requested_limit as usize)
                .collect();
            return Ok(MediaListPage {
                items: page_items,
                total_count: total,
            });
        }

        let upstream_limit = if skip_total_count {
            requested_limit.saturating_add(1)
        } else {
            requested_limit
        };
        let url = build_page_url(
            query.start_index,
            upstream_limit,
            !skip_total_count,
            &primary_term,
        )?;
        let resp = self
            .http
            .get(url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| format_upstream_http_error("Jellyfin", "查询媒体列表", &e))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin Items returned HTTP {}",
                resp.status()
            )));
        }

        let mut body: JellyfinItemsResponse = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Jellyfin Items payload: {e}")))?;

        // 仅当用户输入繁体词且简体归一化未命中时，回退一次原始繁体词查询（支持繁体命名媒体库）
        if body.items.is_empty() {
            if let Some(raw_term) = fallback_term.as_deref() {
                let fb_url = build_page_url(
                    query.start_index,
                    upstream_limit,
                    !skip_total_count,
                    raw_term,
                )?;
                if let Ok(fb_resp) = self
                    .http
                    .get(fb_url)
                    .headers(self.headers_for(conn)?)
                    .send()
                    .await
                {
                    if fb_resp.status().is_success() {
                        if let Ok(fb_body) = fb_resp.json::<JellyfinItemsResponse>().await {
                            body = fb_body;
                        }
                    }
                }
            }
        }

        let mut items: Vec<MediaItem> = body
            .items
            .into_iter()
            .map(|dto| map_jellyfin_item(conn.server.id, dto))
            .collect();

        let has_more = if skip_total_count && items.len() > requested_limit as usize {
            items.truncate(requested_limit as usize);
            true
        } else {
            false
        };

        // 注意：Jellyfin 10.10.x 在 EnableTotalRecordCount=false 时仍会返回 TotalRecordCount = 本页条数，
        // 因此跳过全表计数时必须完全依据 has_more（limit+1 探针）计算 total_count，避免第 2+ 页被误判为末页。
        let total = if skip_total_count {
            if has_more {
                query.start_index as u64 + items.len() as u64 + 1
            } else {
                query.start_index as u64 + items.len() as u64
            }
        } else {
            match body.total_record_count {
                Some(t) if t > 0 => t.max(query.start_index as u64 + items.len() as u64),
                _ if items.is_empty() => 0,
                _ => query.start_index as u64 + items.len() as u64,
            }
        };

        Ok(MediaListPage {
            items,
            total_count: total,
        })
    }

    async fn get_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<MediaItem> {
        let external_item_id = validate_upstream_segment_id(external_item_id)?;
        let uid = self.resolve_user_id(conn)?;
        let url = Self::endpoint(
            &conn.server.base_url,
            &format!("/Users/{uid}/Items/{external_item_id}"),
        )?;
        let resp = self
            .http
            .get(&url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| format_upstream_http_error("Jellyfin", "获取媒体详情", &e))?;

        if resp.status().as_u16() == 404 {
            return Err(AppError::NotFound(format!(
                "Jellyfin media item {external_item_id} not found"
            )));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin Item detail returned HTTP {}",
                resp.status()
            )));
        }

        let dto: JellyfinItemDto = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Jellyfin Item payload: {e}")))?;
        Ok(map_jellyfin_item(conn.server.id, dto))
    }

    fn resolve_direct_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        source: &MediaSource,
    ) -> AppResult<ResolvedUpstreamStream> {
        let external_item_id = validate_upstream_segment_id(external_item_id)?;
        let base = Self::endpoint(
            &conn.server.base_url,
            &format!("/Videos/{external_item_id}/stream"),
        )?;
        let mut url = url::Url::parse(&base).map_err(|e| AppError::Internal(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("static", "true")
            .append_pair("MediaSourceId", &source.external_id);

        Ok(ResolvedUpstreamStream {
            url: url.to_string(),
            headers: vec![
                ("X-MediaBrowser-Token".into(), conn.access_token.clone()),
                (
                    "Authorization".into(),
                    Self::auth_header(&conn.client_id, Some(&conn.access_token)),
                ),
            ],
        })
    }

    fn resolve_subtitle_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        source: &MediaSource,
        stream_index: i32,
    ) -> AppResult<Option<ResolvedUpstreamStream>> {
        let Some(sub) = source
            .subtitle_streams
            .iter()
            .find(|s| s.index == stream_index)
        else {
            return Ok(None);
        };

        let path = if let Some(delivery) = sub.external_path.as_deref() {
            if delivery.starts_with('/') {
                delivery.to_string()
            } else {
                format!("/{delivery}")
            }
        } else {
            format!(
                "/Videos/{external_item_id}/{}/Subtitles/{stream_index}/Stream.vtt",
                source.external_id
            )
        };

        let url = Self::endpoint(&conn.server.base_url, &path)?;
        Ok(Some(ResolvedUpstreamStream {
            url,
            headers: vec![
                ("X-MediaBrowser-Token".into(), conn.access_token.clone()),
                (
                    "Authorization".into(),
                    Self::auth_header(&conn.client_id, Some(&conn.access_token)),
                ),
            ],
        }))
    }

    fn resolve_image_url(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        kind: ImageKind,
    ) -> AppResult<ResolvedUpstreamStream> {
        let external_item_id = validate_upstream_segment_id(external_item_id)?;
        let path = match kind {
            ImageKind::Poster => {
                format!("/Items/{external_item_id}/Images/Primary?maxWidth=480&quality=88")
            }
            ImageKind::Backdrop => {
                format!("/Items/{external_item_id}/Images/Backdrop/0?maxWidth=1280&quality=85")
            }
        };
        let url = Self::endpoint(&conn.server.base_url, &path)?;
        Ok(ResolvedUpstreamStream {
            url,
            headers: vec![("X-MediaBrowser-Token".into(), conn.access_token.clone())],
        })
    }

    async fn report_playback_started(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()> {
        let url = Self::endpoint(&conn.server.base_url, "/Sessions/Playing")?;
        let ticks = (report.position_secs.max(0.0) * TICKS_PER_SECOND) as u64;
        let res = self
            .http
            .post(&url)
            .headers(self.headers_for(conn)?)
            .json(&json!({
                "ItemId": report.external_item_id,
                "MediaSourceId": report.media_source_id,
                "PlaySessionId": report.session_id,
                "PositionTicks": ticks,
                "IsPaused": report.is_paused,
                "PlayMethod": report.play_method,
            }))
            .send()
            .await;
        if let Err(e) = res {
            warn!(error = %redact_text_secrets(&e.to_string()), "Jellyfin playback start reporting failed");
        }
        Ok(())
    }

    async fn report_playback_progress(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()> {
        let url = Self::endpoint(&conn.server.base_url, "/Sessions/Playing/Progress")?;
        let ticks = (report.position_secs.max(0.0) * TICKS_PER_SECOND) as u64;
        let res = self
            .http
            .post(&url)
            .headers(self.headers_for(conn)?)
            .json(&json!({
                "ItemId": report.external_item_id,
                "MediaSourceId": report.media_source_id,
                "PlaySessionId": report.session_id,
                "PositionTicks": ticks,
                "IsPaused": report.is_paused,
                "PlayMethod": report.play_method,
            }))
            .send()
            .await;
        if let Err(e) = res {
            warn!(error = %redact_text_secrets(&e.to_string()), "Jellyfin playback progress reporting failed");
        }
        Ok(())
    }

    async fn report_playback_stopped(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()> {
        let url = Self::endpoint(&conn.server.base_url, "/Sessions/Playing/Stopped")?;
        let ticks = (report.position_secs.max(0.0) * TICKS_PER_SECOND) as u64;
        let res = self
            .http
            .post(&url)
            .headers(self.headers_for(conn)?)
            .json(&json!({
                "ItemId": report.external_item_id,
                "MediaSourceId": report.media_source_id,
                "PlaySessionId": report.session_id,
                "PositionTicks": ticks,
            }))
            .send()
            .await;
        if let Err(e) = res {
            warn!(error = %redact_text_secrets(&e.to_string()), "Jellyfin playback stopped reporting failed");
        }
        Ok(())
    }

    async fn update_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        update: &UpdateMediaItemMetadata,
    ) -> AppResult<MediaItem> {
        let external_item_id = validate_upstream_segment_id(external_item_id)?;
        let uid = self.resolve_user_id(conn)?;
        let get_url = Self::endpoint(
            &conn.server.base_url,
            &format!("/Users/{uid}/Items/{external_item_id}"),
        )?;
        let resp = self
            .http
            .get(&get_url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| {
                AppError::Upstream(format!("failed to load Jellyfin item for edit: {e}"))
            })?;

        if resp.status().as_u16() == 404 {
            return Err(AppError::NotFound(format!(
                "Jellyfin item {external_item_id} not found"
            )));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin returned HTTP {} loading item",
                resp.status()
            )));
        }

        let mut raw: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Jellyfin item JSON: {e}")))?;

        if let Some(obj) = raw.as_object_mut() {
            if let Some(title) = &update.title {
                let trimmed = title.trim();
                if !trimmed.is_empty() {
                    obj.insert("Name".into(), json!(trimmed));
                }
            }
            if let Some(overview) = &update.overview {
                obj.insert("Overview".into(), json!(overview));
            }
            if let Some(year) = update.year {
                obj.insert("ProductionYear".into(), json!(year));
            }
            if let Some(genres) = &update.genres {
                obj.insert("Genres".into(), json!(genres));
            }
            // Jellyfin requires Tags/ProviderIds/Genres arrays to exist when POSTing item updates
            obj.entry("Genres").or_insert_with(|| json!([]));
            obj.entry("Tags").or_insert_with(|| json!([]));
            obj.entry("Studios").or_insert_with(|| json!([]));
            obj.entry("People").or_insert_with(|| json!([]));
            obj.entry("ProviderIds").or_insert_with(|| json!({}));
        }

        let post_url =
            Self::endpoint(&conn.server.base_url, &format!("/Items/{external_item_id}"))?;
        let post_resp = self
            .http
            .post(&post_url)
            .headers(self.headers_for(conn)?)
            .json(&raw)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Jellyfin item update failed: {e}")))?;

        if post_resp.status().as_u16() == 401 || post_resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized(
                "Jellyfin account does not have permission to edit metadata".into(),
            ));
        }
        if !post_resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin item update returned HTTP {}",
                post_resp.status()
            )));
        }

        self.get_media_item(conn, external_item_id).await
    }

    async fn delete_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<()> {
        let external_item_id = validate_upstream_segment_id(external_item_id)?;
        let url = Self::endpoint(&conn.server.base_url, &format!("/Items/{external_item_id}"))?;
        let resp = self
            .http
            .delete(&url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| format_upstream_http_error("Jellyfin", "删除媒体条目", &e))?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized(
                "Jellyfin account does not have permission to delete media items".into(),
            ));
        }
        if resp.status().as_u16() == 404 {
            return Err(AppError::NotFound(format!(
                "Jellyfin item {external_item_id} not found"
            )));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin delete returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    async fn refresh_library(
        &self,
        conn: &ServerConnection,
        library_id: Option<&str>,
    ) -> AppResult<()> {
        self.libraries_cache.write().await.remove(&conn.server.id);
        let path = match library_id {
            Some(id) if !id.is_empty() => {
                let id = validate_upstream_segment_id(id)?;
                format!("/Items/{id}/Refresh?Recursive=true")
            }
            _ => "/Library/Refresh".to_string(),
        };
        let url = Self::endpoint(&conn.server.base_url, &path)?;
        let resp = self
            .http
            .post(&url)
            .headers(self.headers_for(conn)?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Jellyfin library refresh failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Jellyfin library refresh returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::StatusCode,
        routing::{get, post},
        Json, Router,
    };
    use chrono::Utc;
    use smp_core::MediaServer;
    use std::sync::{Arc, Mutex};

    #[tokio::test]
    async fn jellyfin_adapter_mock_server_crud_and_folders() {
        let title_state = Arc::new(Mutex::new("Original Movie".to_string()));
        let deleted_flag = Arc::new(Mutex::new(false));
        let title_for_get = title_state.clone();
        let title_for_post = title_state.clone();
        let del_for_delete = deleted_flag.clone();

        let app = Router::new()
            .route(
                "/System/Info/Public",
                get(|| async {
                    Json(json!({
                        "Id": "mock-jf-1",
                        "ServerName": "Mock Jellyfin",
                        "Version": "10.10.3"
                    }))
                }),
            )
            .route(
                "/Users/AuthenticateByName",
                post(|| async {
                    Json(json!({
                        "AccessToken": "tok-jf-xyz",
                        "ServerId": "mock-jf-1",
                        "User": { "Id": "jf-u1", "Name": "alice", "Policy": { "IsAdministrator": true } }
                    }))
                }),
            )
            .route(
                "/Users/jf-u1/Views",
                get(|| async {
                    Json(json!({
                        "Items": [
                            { "Id": "lib-1", "Name": "Movies", "CollectionType": "movies", "ChildCount": 5 }
                        ],
                        "TotalRecordCount": 1
                    }))
                }),
            )
            .route(
                "/Users/jf-u1/Items",
                get(|| async {
                    Json(json!({
                        "Items": [
                            { "Id": "dir-scifi", "Name": "Sci-Fi", "Type": "Folder", "IsFolder": true, "Path": "/media/movies/Sci-Fi" },
                            { "Id": "mov-1", "Name": "Original Movie", "Type": "Movie", "Path": "/media/movies/film.mkv" }
                        ],
                        "TotalRecordCount": 2
                    }))
                }),
            )
            .route(
                "/Users/jf-u1/Items/mov-1",
                get(move || {
                    let t = title_for_get.lock().unwrap().clone();
                    async move {
                        Json(json!({
                            "Id": "mov-1",
                            "Name": t,
                            "Type": "Movie",
                            "Path": "/media/movies/film.mkv",
                            "RunTimeTicks": 1200000000u64,
                            "MediaSources": [{
                                "Id": "src-jf-1",
                                "Container": "mp4",
                                "SupportsDirectPlay": true,
                                "MediaStreams": [
                                    { "Index": 0, "Type": "Video", "Codec": "h264", "Width": 1920, "Height": 1080, "IsDefault": true },
                                    { "Index": 1, "Type": "Audio", "Codec": "aac", "Channels": 2, "IsDefault": true }
                                ]
                            }]
                        }))
                    }
                }),
            )
            .route(
                "/Items/mov-1",
                post(move |Json(body): Json<serde_json::Value>| {
                    let st = title_for_post.clone();
                    async move {
                        if let Some(new_name) = body.get("Name").and_then(|v| v.as_str()) {
                            *st.lock().unwrap() = new_name.to_string();
                        }
                        StatusCode::NO_CONTENT
                    }
                })
                .delete(move || {
                    let d = del_for_delete.clone();
                    async move {
                        *d.lock().unwrap() = true;
                        StatusCode::NO_CONTENT
                    }
                }),
            )
            .route(
                "/Library/Refresh",
                post(|| async { StatusCode::NO_CONTENT }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let base = format!("http://{addr}");
        let adapter = JellyfinAdapter::new().unwrap();
        let auth = adapter
            .authenticate(
                &base,
                "cid-jf",
                &AuthCredentials {
                    username: Some("alice".into()),
                    password: Some("secret".into()),
                    api_key: None,
                    access_token: None,
                    domain: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(auth.server_info.server_type, MediaServerType::Jellyfin);
        assert_eq!(auth.access_token, "tok-jf-xyz");

        let conn = ServerConnection {
            server: MediaServer {
                id: Uuid::new_v4(),
                name: auth.server_info.name,
                server_type: MediaServerType::Jellyfin,
                base_url: base,
                external_server_id: Some(auth.server_info.external_id),
                server_version: Some(auth.server_info.version),
                user_id: Some("jf-u1".into()),
                username: Some("alice".into()),
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
            access_token: auth.access_token,
            client_id: "cid-jf".into(),
        };

        let page = adapter
            .list_media_items(
                &conn,
                &MediaQuery {
                    library_id: Some("lib-1".into()),
                    folder_mode: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].item_type, MediaItemType::Folder);
        assert_eq!(
            page.items[0].file_path.as_deref(),
            Some("/media/movies/Sci-Fi")
        );

        let updated = adapter
            .update_media_item(
                &conn,
                "mov-1",
                &UpdateMediaItemMetadata {
                    title: Some("Renamed Movie".into()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(updated.title, "Renamed Movie");

        adapter.delete_media_item(&conn, "mov-1").await.unwrap();
        assert!(*deleted_flag.lock().unwrap());

        adapter.refresh_library(&conn, None).await.unwrap();
    }
}
