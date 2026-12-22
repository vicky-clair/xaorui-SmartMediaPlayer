//! Plex 媒体服务器独立适配器（与 Emby/Jellyfin 严格隔离）。
//! 支持现代 Plex PIN OAuth 登录与 X-Plex-Token 认证、文件夹浏览、时间线同步及元数据编辑/删除。

use async_trait::async_trait;
use chrono::DateTime;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT};
use serde::{Deserialize, Serialize};
use smp_adapters::{
    build_safe_http_client, media_item_matches_tokens, search_requires_client_filter,
    split_search_tokens, upstream_search_terms, validate_upstream_segment_id, AuthCredentials,
    AuthResult, ImageKind, MediaListPage, MediaQuery, MediaServerAdapter, PlaybackReport,
    ResolvedUpstreamStream,
};
use smp_core::{
    validate_server_url, AdapterCapabilities, AppError, AppResult, AudioStream, Library, MediaItem,
    MediaItemType, MediaServerType, MediaSortBy, MediaSource, MediaStream, ServerConnection,
    ServerInfo, ServerUser, SortOrder, StreamKind, SubtitleStream, UpdateMediaItemMetadata,
    VideoStream,
};
use tracing::warn;
use uuid::Uuid;

#[derive(Clone)]
pub struct PlexAdapter {
    http: reqwest::Client,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlexPinResponse {
    pub id: u64,
    pub code: String,
    pub auth_url: String,
    pub client_id: String,
    pub auth_token: Option<String>,
}

impl PlexAdapter {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            http: build_safe_http_client(20)?,
        })
    }

    fn base_headers(&self, client_id: &str, token: Option<&str>) -> AppResult<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(
            "X-Plex-Product",
            HeaderValue::from_static("SmartMediaPlayer"),
        );
        headers.insert("X-Plex-Version", HeaderValue::from_static("0.1.0"));
        headers.insert("X-Plex-Platform", HeaderValue::from_static("Web"));
        headers.insert(
            "X-Plex-Client-Identifier",
            HeaderValue::from_str(client_id)
                .map_err(|_| AppError::Internal("invalid plex client_id".into()))?,
        );
        if let Some(tok) = token.filter(|s| !s.is_empty()) {
            headers.insert(
                "X-Plex-Token",
                HeaderValue::from_str(tok)
                    .map_err(|_| AppError::Unauthorized("invalid plex token".into()))?,
            );
        }
        Ok(headers)
    }

    fn endpoint(base_url: &str, path: &str) -> AppResult<String> {
        let url = validate_server_url(base_url)?;
        let base = url.as_str().trim_end_matches('/');
        Ok(format!("{base}{path}"))
    }

    /// Creates a Plex.tv PIN for modern OAuth-style authentication (preferred Plex auth flow).
    pub async fn create_pin(&self, client_id: &str) -> AppResult<PlexPinResponse> {
        let resp = self
            .http
            .post("https://plex.tv/api/v2/pins?strong=true")
            .headers(self.base_headers(client_id, None)?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to create Plex PIN: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex PIN endpoint returned HTTP {}",
                resp.status()
            )));
        }

        let raw: PlexTvPinDto = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex PIN payload: {e}")))?;

        let auth_url = format!(
            "https://app.plex.tv/auth#?clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D=SmartMediaPlayer",
            urlencoding_simple(client_id),
            urlencoding_simple(&raw.code)
        );

        Ok(PlexPinResponse {
            id: raw.id,
            code: raw.code,
            auth_url,
            client_id: client_id.to_string(),
            auth_token: raw.auth_token,
        })
    }

    pub async fn check_pin(&self, pin_id: u64, client_id: &str) -> AppResult<PlexPinResponse> {
        let url = format!("https://plex.tv/api/v2/pins/{pin_id}");
        let resp = self
            .http
            .get(&url)
            .headers(self.base_headers(client_id, None)?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to check Plex PIN: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex PIN status returned HTTP {}",
                resp.status()
            )));
        }

        let raw: PlexTvPinDto = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex PIN status payload: {e}")))?;

        let auth_url = format!(
            "https://app.plex.tv/auth#?clientID={}&code={}&context%5Bdevice%5D%5Bproduct%5D=SmartMediaPlayer",
            urlencoding_simple(client_id),
            urlencoding_simple(&raw.code)
        );

        Ok(PlexPinResponse {
            id: raw.id,
            code: raw.code,
            auth_url,
            client_id: client_id.to_string(),
            auth_token: raw.auth_token,
        })
    }
}

fn urlencoding_simple(input: &str) -> String {
    url::form_urlencoded::byte_serialize(input.as_bytes()).collect()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexTvPinDto {
    id: u64,
    code: String,
    auth_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PlexEnvelope<T> {
    #[serde(rename = "MediaContainer")]
    media_container: T,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexIdentityContainer {
    machine_identifier: Option<String>,
    friendly_name: Option<String>,
    version: Option<String>,
    my_plex_username: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexSectionsContainer {
    #[serde(rename = "Directory", default)]
    directory: Vec<PlexDirectoryDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexDirectoryDto {
    key: String,
    title: String,
    #[serde(rename = "type")]
    section_type: Option<String>,
    thumb: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexMetadataContainer {
    total_size: Option<u64>,
    size: Option<u64>,
    #[serde(rename = "Metadata", default)]
    metadata: Vec<PlexMetadataDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexMetadataDto {
    #[serde(default)]
    rating_key: Option<String>,
    key: Option<String>,
    title: Option<String>,
    original_title: Option<String>,
    #[serde(rename = "type")]
    media_type: Option<String>,
    summary: Option<String>,
    year: Option<i32>,
    rating: Option<f32>,
    duration: Option<u64>,
    view_offset: Option<u64>,
    view_count: Option<u64>,
    grandparent_title: Option<String>,
    grandparent_rating_key: Option<String>,
    parent_index: Option<i32>,
    index: Option<i32>,
    thumb: Option<String>,
    art: Option<String>,
    added_at: Option<i64>,
    updated_at: Option<i64>,
    #[serde(rename = "Genre", default)]
    genre: Vec<PlexTagDto>,
    #[serde(rename = "Media", default)]
    media: Vec<PlexMediaDto>,
}

#[derive(Debug, Deserialize)]
struct PlexTagDto {
    tag: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexMediaDto {
    id: Option<serde_json::Value>,
    container: Option<String>,
    bitrate: Option<u64>,
    duration: Option<u64>,
    width: Option<u32>,
    height: Option<u32>,
    video_codec: Option<String>,
    audio_codec: Option<String>,
    #[serde(rename = "Part", default)]
    part: Vec<PlexPartDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexPartDto {
    id: Option<serde_json::Value>,
    key: Option<String>,
    file: Option<String>,
    container: Option<String>,
    size: Option<u64>,
    duration: Option<u64>,
    #[serde(rename = "Stream", default)]
    stream: Vec<PlexStreamDto>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlexStreamDto {
    #[allow(dead_code)]
    id: Option<serde_json::Value>,
    index: Option<i32>,
    stream_type: u8, // 1=video, 2=audio, 3=subtitle
    codec: Option<String>,
    profile: Option<String>,
    language_code: Option<String>,
    language: Option<String>,
    display_title: Option<String>,
    title: Option<String>,
    default: Option<bool>,
    forced: Option<bool>,
    key: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    frame_rate: Option<f32>,
    bitrate: Option<u64>,
    bit_depth: Option<u8>,
    channels: Option<u32>,
    sampling_rate: Option<u32>,
    color_space: Option<String>,
    color_trc: Option<String>,
}

fn value_to_id(v: Option<serde_json::Value>, fallback: &str) -> String {
    match v {
        Some(serde_json::Value::String(s)) => s,
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => fallback.to_string(),
    }
}

fn map_plex_item(server_id: Uuid, dto: PlexMetadataDto) -> MediaItem {
    let is_folder_key = dto.rating_key.is_none()
        && dto
            .key
            .as_deref()
            .map(|k| k.contains("/folder"))
            .unwrap_or(false);

    let item_type = if is_folder_key {
        MediaItemType::Folder
    } else {
        match dto.media_type.as_deref().unwrap_or("") {
            "movie" => MediaItemType::Movie,
            "show" => MediaItemType::Series,
            "season" => MediaItemType::Season,
            "episode" => MediaItemType::Episode,
            "clip" | "video" => MediaItemType::Video,
            "folder" => MediaItemType::Folder,
            _ => MediaItemType::Other,
        }
    };

    let external_id = dto
        .rating_key
        .or_else(|| dto.key.clone())
        .unwrap_or_else(|| "unknown".into());

    let first_file_path = dto
        .media
        .first()
        .and_then(|m| m.part.first())
        .and_then(|p| p.file.clone());

    let mut media_sources = Vec::new();
    for (m_idx, m) in dto.media.into_iter().enumerate() {
        for (p_idx, p) in m.part.into_iter().enumerate() {
            let source_id = value_to_id(p.id.or(m.id.clone()), &format!("part-{m_idx}-{p_idx}"));
            let container = p
                .container
                .or_else(|| m.container.clone())
                .unwrap_or_else(|| "mp4".into())
                .to_ascii_lowercase();

            let mut streams = Vec::new();
            let mut video_streams = Vec::new();
            let mut audio_streams = Vec::new();
            let mut subtitle_streams = Vec::new();

            for (s_idx, st) in p.stream.into_iter().enumerate() {
                let idx = st.index.unwrap_or(s_idx as i32);
                let codec = st
                    .codec
                    .unwrap_or_else(|| "unknown".into())
                    .to_ascii_lowercase();
                let language = st.language_code.or(st.language);
                let title = st.display_title.or(st.title);
                let is_default = st.default.unwrap_or(false);
                let is_forced = st.forced.unwrap_or(false);

                let kind = match st.stream_type {
                    1 => StreamKind::Video,
                    2 => StreamKind::Audio,
                    3 => StreamKind::Subtitle,
                    _ => StreamKind::Other,
                };

                streams.push(MediaStream {
                    index: idx,
                    kind,
                    codec: codec.clone(),
                    language: language.clone(),
                    title: title.clone(),
                    is_default,
                    is_forced,
                });

                match kind {
                    StreamKind::Video => {
                        let is_hdr = matches!(
                            st.color_trc.as_deref(),
                            Some("smpte2084") | Some("arib-std-b67")
                        );
                        video_streams.push(VideoStream {
                            index: idx,
                            codec,
                            profile: st.profile,
                            width: st.width.or(m.width).unwrap_or(0),
                            height: st.height.or(m.height).unwrap_or(0),
                            frame_rate: st.frame_rate,
                            bitrate_bps: st.bitrate.map(|k| k * 1000),
                            bit_depth: st.bit_depth,
                            color_space: st.color_space,
                            color_transfer: st.color_trc,
                            is_hdr,
                            is_default,
                        });
                    }
                    StreamKind::Audio => {
                        audio_streams.push(AudioStream {
                            index: idx,
                            codec,
                            channels: st.channels,
                            sample_rate: st.sampling_rate,
                            bitrate_bps: st.bitrate.map(|k| k * 1000),
                            language,
                            title,
                            is_default,
                        });
                    }
                    StreamKind::Subtitle => {
                        let is_text_based = SubtitleStream::codec_is_text_based(&codec);
                        subtitle_streams.push(SubtitleStream {
                            index: idx,
                            codec,
                            language,
                            title,
                            is_default,
                            is_forced,
                            is_external: st.key.is_some(),
                            is_text_based,
                            external_path: st.key,
                        });
                    }
                    _ => {}
                }
            }

            // Fallback when Plex summary metadata omits Stream[] array
            if video_streams.is_empty() {
                if let Some(vc) = m.video_codec.clone() {
                    video_streams.push(VideoStream {
                        index: 0,
                        codec: vc.to_ascii_lowercase(),
                        profile: None,
                        width: m.width.unwrap_or(0),
                        height: m.height.unwrap_or(0),
                        frame_rate: None,
                        bitrate_bps: m.bitrate.map(|k| k * 1000),
                        bit_depth: None,
                        color_space: None,
                        color_transfer: None,
                        is_hdr: false,
                        is_default: true,
                    });
                }
            }
            if audio_streams.is_empty() {
                if let Some(ac) = m.audio_codec.clone() {
                    audio_streams.push(AudioStream {
                        index: 1,
                        codec: ac.to_ascii_lowercase(),
                        channels: Some(2),
                        sample_rate: None,
                        bitrate_bps: None,
                        language: None,
                        title: None,
                        is_default: true,
                    });
                }
            }

            media_sources.push(MediaSource {
                external_id: source_id,
                name: None,
                container,
                size_bytes: p.size,
                bitrate_bps: m.bitrate.map(|k| k * 1000),
                duration_secs: p.duration.or(m.duration).map(|ms| ms as f64 / 1000.0),
                supports_direct_play: p.key.is_some(),
                streams,
                video_streams,
                audio_streams,
                subtitle_streams,
                direct_stream_path: p.key,
            });
        }
    }

    let date_added = dto.added_at.and_then(|ts| DateTime::from_timestamp(ts, 0));
    let date_modified = dto
        .updated_at
        .and_then(|ts| DateTime::from_timestamp(ts, 0))
        .or(date_added);

    MediaItem {
        server_id,
        server_type: MediaServerType::Plex,
        external_id,
        title: dto.title.unwrap_or_else(|| "Untitled".into()),
        original_title: dto.original_title,
        item_type,
        overview: dto.summary,
        year: dto.year,
        rating: dto.rating,
        runtime_secs: dto.duration.map(|ms| ms as f64 / 1000.0),
        resume_position_secs: dto
            .view_offset
            .filter(|&v| v > 0)
            .map(|ms| ms as f64 / 1000.0),
        watched: dto.view_count.unwrap_or(0) > 0,
        series_name: dto.grandparent_title,
        series_id: dto.grandparent_rating_key,
        season_number: dto.parent_index,
        episode_number: dto.index,
        genres: dto.genre.into_iter().map(|g| g.tag).collect(),
        has_poster: dto.thumb.is_some(),
        has_backdrop: dto.art.is_some(),
        file_path: first_file_path,
        date_added,
        date_modified,
        media_sources,
    }
}

#[async_trait]
impl MediaServerAdapter for PlexAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            supports_username_password_auth: false,
            supports_api_key_auth: true,
            supports_pin_auth: true,
            supports_progress_reporting: true,
            supports_direct_stream: true,
            supports_external_subtitles: true,
            supports_folder_browsing: true,
            supports_item_edit: true,
            supports_item_delete: true,
        }
    }

    async fn validate_connection(&self, base_url: &str) -> AppResult<ServerInfo> {
        let url = Self::endpoint(base_url, "/identity")?;
        let resp = self
            .http
            .get(&url)
            .header(ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to reach Plex server: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex server /identity returned HTTP {}",
                resp.status()
            )));
        }

        let env: PlexEnvelope<PlexIdentityContainer> = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex identity payload: {e}")))?;

        Ok(ServerInfo {
            external_id: env
                .media_container
                .machine_identifier
                .unwrap_or_else(|| "plex-unknown".into()),
            name: env
                .media_container
                .friendly_name
                .unwrap_or_else(|| "Plex Media Server".into()),
            version: env
                .media_container
                .version
                .unwrap_or_else(|| "unknown".into()),
            server_type: MediaServerType::Plex,
        })
    }

    async fn authenticate(
        &self,
        base_url: &str,
        client_id: &str,
        creds: &AuthCredentials,
    ) -> AppResult<AuthResult> {
        let token = creds
            .access_token
            .as_deref()
            .or(creds.api_key.as_deref())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                AppError::BadRequest(
                    "Plex token is required (obtain via Plex PIN login or X-Plex-Token)".into(),
                )
            })?;

        let url = Self::endpoint(base_url, "/")?;
        let resp = self
            .http
            .get(&url)
            .headers(self.base_headers(client_id, Some(token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to authenticate with Plex: {e}")))?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized("invalid Plex token".into()));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex server returned HTTP {}",
                resp.status()
            )));
        }

        let env: PlexEnvelope<PlexIdentityContainer> = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex root payload: {e}")))?;

        let username = env
            .media_container
            .my_plex_username
            .clone()
            .unwrap_or_else(|| "plex-user".into());

        Ok(AuthResult {
            access_token: token.to_string(),
            user: Some(ServerUser {
                external_id: username.clone(),
                username,
                is_admin: true,
            }),
            server_info: ServerInfo {
                external_id: env
                    .media_container
                    .machine_identifier
                    .unwrap_or_else(|| "plex-unknown".into()),
                name: env
                    .media_container
                    .friendly_name
                    .unwrap_or_else(|| "Plex Media Server".into()),
                version: env
                    .media_container
                    .version
                    .unwrap_or_else(|| "unknown".into()),
                server_type: MediaServerType::Plex,
            },
        })
    }

    async fn get_server_info(&self, conn: &ServerConnection) -> AppResult<ServerInfo> {
        let url = Self::endpoint(&conn.server.base_url, "/")?;
        let resp = self
            .http
            .get(&url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to fetch Plex info: {e}")))?;
        let env: PlexEnvelope<PlexIdentityContainer> = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex info payload: {e}")))?;
        Ok(ServerInfo {
            external_id: env
                .media_container
                .machine_identifier
                .unwrap_or_else(|| "plex-unknown".into()),
            name: env
                .media_container
                .friendly_name
                .unwrap_or_else(|| "Plex Media Server".into()),
            version: env
                .media_container
                .version
                .unwrap_or_else(|| "unknown".into()),
            server_type: MediaServerType::Plex,
        })
    }

    async fn get_current_user(&self, conn: &ServerConnection) -> AppResult<Option<ServerUser>> {
        Ok(conn.server.username.clone().map(|u| ServerUser {
            external_id: conn.server.user_id.clone().unwrap_or_else(|| u.clone()),
            username: u,
            is_admin: true,
        }))
    }

    async fn list_libraries(&self, conn: &ServerConnection) -> AppResult<Vec<Library>> {
        let url = Self::endpoint(&conn.server.base_url, "/library/sections")?;
        let resp = self
            .http
            .get(&url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to list Plex libraries: {e}")))?;

        if resp.status().as_u16() == 401 {
            return Err(AppError::Unauthorized("Plex token rejected".into()));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex /library/sections returned HTTP {}",
                resp.status()
            )));
        }

        let env: PlexEnvelope<PlexSectionsContainer> = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex sections payload: {e}")))?;

        Ok(env
            .media_container
            .directory
            .into_iter()
            .map(|d| Library {
                server_id: conn.server.id,
                server_type: MediaServerType::Plex,
                external_id: d.key,
                name: d.title,
                collection_type: d.section_type.unwrap_or_else(|| "movie".into()),
                item_count: None,
                has_image: d.thumb.is_some(),
            })
            .collect())
    }

    async fn list_media_items(
        &self,
        conn: &ServerConnection,
        query: &MediaQuery,
    ) -> AppResult<MediaListPage> {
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
        let path = if query.resume_only {
            "/library/onDeck".to_string()
        } else if let Some(parent) = query.parent_id.as_deref() {
            if parent.starts_with("/library/") {
                parent.to_string()
            } else {
                format!("/library/metadata/{parent}/children")
            }
        } else if let Some(lib) = query.library_id.as_deref() {
            if query.folder_mode && !has_search {
                format!("/library/sections/{lib}/folder")
            } else if query.latest_only {
                format!("/library/sections/{lib}/recentlyAdded")
            } else {
                format!("/library/sections/{lib}/all")
            }
        } else if has_search {
            "/search".to_string()
        } else {
            "/library/recentlyAdded".to_string()
        };

        let base_url = Self::endpoint(&conn.server.base_url, &path)?;
        let (primary_term, fallback_term) = upstream_search_terms(&search_tokens);
        let build_page_url = |start: u32, size: u32, search_term: &str| -> AppResult<url::Url> {
            let mut url =
                url::Url::parse(&base_url).map_err(|e| AppError::Internal(e.to_string()))?;
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("X-Plex-Container-Start", &start.to_string());
            pairs.append_pair("X-Plex-Container-Size", &size.to_string());
            if has_search && !search_term.is_empty() {
                pairs.append_pair("query", search_term);
                pairs.append_pair("title", search_term);
            }
            if let Some(sort_by) = query.sort_by {
                let key = match sort_by {
                    MediaSortBy::Title => "titleSort",
                    MediaSortBy::DateAdded => "addedAt",
                    MediaSortBy::DateModified => "updatedAt",
                    MediaSortBy::ReleaseDate => "originallyAvailableAt",
                    MediaSortBy::Rating => "rating",
                    MediaSortBy::Runtime => "duration",
                };
                let dir = match query.sort_order.unwrap_or(SortOrder::Asc) {
                    SortOrder::Asc => "asc",
                    SortOrder::Desc => "desc",
                };
                pairs.append_pair("sort", &format!("{key}:{dir}"));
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
                let url = build_page_url(batch * BATCH_SIZE, BATCH_SIZE, &primary_term)?;
                let resp = self
                    .http
                    .get(url)
                    .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
                    .send()
                    .await
                    .map_err(|e| AppError::Upstream(format!("failed to list Plex items: {e}")))?;
                if !resp.status().is_success() {
                    return Err(AppError::Upstream(format!(
                        "Plex media list returned HTTP {}",
                        resp.status()
                    )));
                }
                let env: PlexEnvelope<PlexMetadataContainer> = resp
                    .json()
                    .await
                    .map_err(|e| AppError::Upstream(format!("invalid Plex items payload: {e}")))?;
                let fetched_len = env.media_container.metadata.len();
                for dto in env.media_container.metadata {
                    let it = map_plex_item(conn.server.id, dto);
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

        let url = build_page_url(query.start_index, requested_limit, &primary_term)?;
        let resp = self
            .http
            .get(url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to list Plex items: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex media list returned HTTP {}",
                resp.status()
            )));
        }

        let mut env: PlexEnvelope<PlexMetadataContainer> = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex items payload: {e}")))?;

        if env.media_container.metadata.is_empty() {
            if let Some(raw_term) = fallback_term.as_deref() {
                let fb_url = build_page_url(query.start_index, requested_limit, raw_term)?;
                if let Ok(fb_resp) = self
                    .http
                    .get(fb_url)
                    .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
                    .send()
                    .await
                {
                    if fb_resp.status().is_success() {
                        if let Ok(fb_env) =
                            fb_resp.json::<PlexEnvelope<PlexMetadataContainer>>().await
                        {
                            env = fb_env;
                        }
                    }
                }
            }
        }

        let items: Vec<MediaItem> = env
            .media_container
            .metadata
            .into_iter()
            .map(|dto| map_plex_item(conn.server.id, dto))
            .collect();

        let total = env
            .media_container
            .total_size
            .or(env.media_container.size)
            .unwrap_or(items.len() as u64)
            .max(if items.is_empty() {
                0
            } else {
                query.start_index as u64 + items.len() as u64
            });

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
        let url = Self::endpoint(
            &conn.server.base_url,
            &format!("/library/metadata/{external_item_id}"),
        )?;
        let resp = self
            .http
            .get(&url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("failed to fetch Plex metadata: {e}")))?;

        if resp.status().as_u16() == 404 {
            return Err(AppError::NotFound(format!(
                "Plex item {external_item_id} not found"
            )));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex metadata returned HTTP {}",
                resp.status()
            )));
        }

        let env: PlexEnvelope<PlexMetadataContainer> = resp
            .json()
            .await
            .map_err(|e| AppError::Upstream(format!("invalid Plex metadata payload: {e}")))?;

        let dto = env
            .media_container
            .metadata
            .into_iter()
            .next()
            .ok_or_else(|| AppError::NotFound(format!("Plex item {external_item_id} not found")))?;

        Ok(map_plex_item(conn.server.id, dto))
    }

    fn resolve_direct_stream(
        &self,
        conn: &ServerConnection,
        _external_item_id: &str,
        source: &MediaSource,
    ) -> AppResult<ResolvedUpstreamStream> {
        let part_path = source
            .direct_stream_path
            .as_deref()
            .ok_or_else(|| AppError::NotFound("Plex media part has no stream path".into()))?;
        let url = Self::endpoint(&conn.server.base_url, part_path)?;
        Ok(ResolvedUpstreamStream {
            url,
            headers: vec![
                ("X-Plex-Token".into(), conn.access_token.clone()),
                ("X-Plex-Client-Identifier".into(), conn.client_id.clone()),
            ],
        })
    }

    fn resolve_subtitle_stream(
        &self,
        conn: &ServerConnection,
        _external_item_id: &str,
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
        let Some(ext_path) = sub.external_path.as_deref() else {
            return Ok(None);
        };
        let url = Self::endpoint(&conn.server.base_url, ext_path)?;
        Ok(Some(ResolvedUpstreamStream {
            url,
            headers: vec![
                ("X-Plex-Token".into(), conn.access_token.clone()),
                ("X-Plex-Client-Identifier".into(), conn.client_id.clone()),
            ],
        }))
    }

    fn resolve_image_url(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        kind: ImageKind,
    ) -> AppResult<ResolvedUpstreamStream> {
        let sub_path = match kind {
            ImageKind::Poster => format!("/library/metadata/{external_item_id}/thumb"),
            ImageKind::Backdrop => format!("/library/metadata/{external_item_id}/art"),
        };
        let url = Self::endpoint(&conn.server.base_url, &sub_path)?;
        Ok(ResolvedUpstreamStream {
            url,
            headers: vec![
                ("X-Plex-Token".into(), conn.access_token.clone()),
                ("X-Plex-Client-Identifier".into(), conn.client_id.clone()),
            ],
        })
    }

    async fn report_playback_started(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()> {
        self.send_timeline(conn, report, "playing").await
    }

    async fn report_playback_progress(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()> {
        let state = if report.is_paused {
            "paused"
        } else {
            "playing"
        };
        self.send_timeline(conn, report, state).await
    }

    async fn report_playback_stopped(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()> {
        self.send_timeline(conn, report, "stopped").await
    }

    async fn update_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        update: &UpdateMediaItemMetadata,
    ) -> AppResult<MediaItem> {
        let external_item_id = validate_upstream_segment_id(external_item_id)?;
        let base = Self::endpoint(
            &conn.server.base_url,
            &format!("/library/metadata/{external_item_id}"),
        )?;
        let mut url = url::Url::parse(&base).map_err(|e| AppError::Internal(e.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(title) = &update.title {
                let trimmed = title.trim();
                if !trimmed.is_empty() {
                    pairs.append_pair("title.value", trimmed);
                    pairs.append_pair("title.locked", "1");
                }
            }
            if let Some(overview) = &update.overview {
                pairs.append_pair("summary.value", overview);
                pairs.append_pair("summary.locked", "1");
            }
            if let Some(year) = update.year {
                pairs.append_pair("year.value", &year.to_string());
                pairs.append_pair("year.locked", "1");
            }
        }

        let resp = self
            .http
            .put(url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Plex metadata update failed: {e}")))?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized(
                "Plex account does not have permission to edit metadata".into(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex metadata update returned HTTP {}",
                resp.status()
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
        let url = Self::endpoint(
            &conn.server.base_url,
            &format!("/library/metadata/{external_item_id}"),
        )?;
        let resp = self
            .http
            .delete(&url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Plex item delete failed: {e}")))?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized(
                "Plex server rejected deletion (check 'Allow media deletion' in Plex settings)"
                    .into(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex delete returned HTTP {}",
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
        let path = match library_id {
            Some(id) if !id.is_empty() => {
                let id = validate_upstream_segment_id(id)?;
                format!("/library/sections/{id}/refresh")
            }
            _ => "/library/sections/all/refresh".to_string(),
        };
        let url = Self::endpoint(&conn.server.base_url, &path)?;
        let resp = self
            .http
            .get(&url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("Plex library refresh failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "Plex library refresh returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }
}

impl PlexAdapter {
    async fn send_timeline(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
        state: &str,
    ) -> AppResult<()> {
        let base = Self::endpoint(&conn.server.base_url, "/:/timeline")?;
        let mut url = url::Url::parse(&base).map_err(|e| AppError::Internal(e.to_string()))?;
        let time_ms = (report.position_secs.max(0.0) * 1000.0) as u64;
        let duration_ms = (report.duration_secs.unwrap_or(0.0).max(0.0) * 1000.0) as u64;
        url.query_pairs_mut()
            .append_pair("ratingKey", &report.external_item_id)
            .append_pair(
                "key",
                &format!("/library/metadata/{}", report.external_item_id),
            )
            .append_pair("state", state)
            .append_pair("time", &time_ms.to_string())
            .append_pair("duration", &duration_ms.to_string());

        let res = self
            .http
            .get(url)
            .headers(self.base_headers(&conn.client_id, Some(&conn.access_token))?)
            .send()
            .await;
        if let Err(e) = res {
            warn!(error = %e, "Plex timeline reporting failed");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};
    use chrono::Utc;
    use serde_json::json;
    use smp_core::MediaServer;

    #[tokio::test]
    async fn plex_adapter_mock_server_flow() {
        let app = Router::new()
            .route(
                "/identity",
                get(|| async {
                    Json(json!({
                        "MediaContainer": {
                            "machineIdentifier": "plex-mid-1",
                            "friendlyName": "Mock Plex",
                            "version": "1.41.0"
                        }
                    }))
                }),
            )
            .route(
                "/",
                get(|| async {
                    Json(json!({
                        "MediaContainer": {
                            "machineIdentifier": "plex-mid-1",
                            "friendlyName": "Mock Plex",
                            "version": "1.41.0",
                            "myPlexUsername": "plexer"
                        }
                    }))
                }),
            )
            .route(
                "/library/sections",
                get(|| async {
                    Json(json!({
                        "MediaContainer": {
                            "Directory": [
                                { "key": "1", "title": "Movies", "type": "movie" }
                            ]
                        }
                    }))
                }),
            )
            .route(
                "/library/metadata/42",
                get(|| async {
                    Json(json!({
                        "MediaContainer": {
                            "Metadata": [{
                                "ratingKey": "42",
                                "title": "Plex Test Film",
                                "type": "movie",
                                "duration": 120000,
                                "Media": [{
                                    "id": 100,
                                    "container": "mp4",
                                    "bitrate": 4500,
                                    "Part": [{
                                        "id": 200,
                                        "key": "/library/parts/200/file.mp4",
                                        "container": "mp4",
                                        "Stream": [
                                            { "index": 0, "streamType": 1, "codec": "h264", "width": 1920, "height": 1080, "default": true },
                                            { "index": 1, "streamType": 2, "codec": "aac", "channels": 2, "languageCode": "eng", "default": true },
                                            { "index": 2, "streamType": 3, "codec": "srt", "languageCode": "chi", "key": "/library/streams/300" }
                                        ]
                                    }]
                                }]
                            }]
                        }
                    }))
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let base = format!("http://{addr}");
        let adapter = PlexAdapter::new().unwrap();
        let auth = adapter
            .authenticate(
                &base,
                "smp-cid",
                &AuthCredentials {
                    username: None,
                    password: None,
                    api_key: None,
                    access_token: Some("plex-tok-abc".into()),
                    domain: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(auth.server_info.name, "Mock Plex");

        let conn = ServerConnection {
            server: MediaServer {
                id: Uuid::new_v4(),
                name: auth.server_info.name,
                server_type: MediaServerType::Plex,
                base_url: base,
                external_server_id: Some(auth.server_info.external_id),
                server_version: Some(auth.server_info.version),
                user_id: Some("plexer".into()),
                username: Some("plexer".into()),
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
            access_token: auth.access_token,
            client_id: "smp-cid".into(),
        };

        let libs = adapter.list_libraries(&conn).await.unwrap();
        assert_eq!(libs.len(), 1);
        assert_eq!(libs[0].external_id, "1");

        let item = adapter.get_media_item(&conn, "42").await.unwrap();
        assert_eq!(item.title, "Plex Test Film");
        assert_eq!(item.media_sources[0].video_streams[0].codec, "h264");
        assert!(item.media_sources[0].subtitle_streams[0].is_external);
    }
}
