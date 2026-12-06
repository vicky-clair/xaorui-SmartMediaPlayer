//! WebDAV 独立媒体源适配器（ADR-0003，与 Emby/Jellyfin/Plex/Samba 严格隔离）。
//! 支持标准 WebDAV PROPFIND (Depth:1) 浏览、Basic Auth、HTTP 206 Byte-Range 直通流、
//! 同目录字幕发现（.vtt/.srt/.ass）、MOVE 重命名与 DELETE 删除。

use async_trait::async_trait;
use base64::{
    engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL},
    Engine,
};
use chrono::{DateTime, Utc};
use reqwest::{
    header::{HeaderMap, HeaderValue, AUTHORIZATION, CONTENT_TYPE},
    Method,
};
use serde::{Deserialize, Serialize};
use smp_adapters::{
    build_safe_http_client, matches_search_tokens, sort_media_items, split_search_tokens,
    AuthCredentials, AuthResult, ImageKind, MediaListPage, MediaQuery, MediaServerAdapter,
    PlaybackReport, ResolvedUpstreamStream,
};
use smp_core::{
    validate_server_url, AdapterCapabilities, AppError, AppResult, AudioStream, Library, MediaItem,
    MediaItemType, MediaServerType, MediaSortBy, MediaSource, ServerConnection, ServerInfo,
    ServerUser, SortOrder, SubtitleStream, UpdateMediaItemMetadata, VideoStream,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use tokio::task::JoinSet;
use url::Url;
use uuid::Uuid;

/// WebDAV 目录列表内存缓存 TTL（秒）；手动刷新或改名/删除后立即失效。
const DAV_DIR_CACHE_TTL: Duration = Duration::from_secs(60);

const PROPFIND_BODY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:">
  <d:prop>
    <d:displayname/>
    <d:resourcetype/>
    <d:getcontentlength/>
    <d:getlastmodified/>
  </d:prop>
</d:propfind>"#;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct WebDavCredsPayload {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
}

#[derive(Debug, Clone)]
struct DavEntry {
    name: String,
    rel_path: String,
    is_dir: bool,
    size_bytes: Option<u64>,
    modified_at: Option<DateTime<Utc>>,
}

type DavDirCache = Arc<RwLock<HashMap<(String, String), (Instant, Vec<DavEntry>)>>>;

#[derive(Clone)]
pub struct WebDavAdapter {
    http: reqwest::Client,
    dir_cache: DavDirCache,
}

impl WebDavAdapter {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            http: build_safe_http_client(12)?,
            dir_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    async fn invalidate_cache(&self, base_url: &str) {
        let mut guard = self.dir_cache.write().await;
        guard.retain(|(b, _), _| b != base_url);
    }

    /// 将相对路径编码为 URL 安全的外部条目 ID（避免路径斜杠干扰路由段）。
    pub fn encode_id(rel_path: &str) -> String {
        B64_URL.encode(rel_path.trim_matches('/').as_bytes())
    }

    /// 解码 URL 安全的外部条目 ID，并拒绝任何包含路径穿越的非法值。
    pub fn decode_id(external_id: &str) -> AppResult<String> {
        if external_id == "root" || external_id.is_empty() {
            return Ok(String::new());
        }
        let raw = B64_URL
            .decode(external_id)
            .map_err(|_| AppError::BadRequest("invalid WebDAV item identifier".into()))?;
        let s = String::from_utf8(raw)
            .map_err(|_| AppError::BadRequest("WebDAV item identifier is not UTF-8".into()))?;
        sanitize_rel_path(&s)
    }

    fn parse_creds(token: &str) -> WebDavCredsPayload {
        if token.trim().is_empty() {
            return WebDavCredsPayload::default();
        }
        serde_json::from_str(token).unwrap_or_default()
    }

    fn basic_auth_header(username: &str, password: &str) -> Option<String> {
        if username.is_empty() && password.is_empty() {
            return None;
        }
        let encoded = B64_STD.encode(format!("{username}:{password}"));
        Some(format!("Basic {encoded}"))
    }

    fn build_headers(username: &str, password: &str, depth: Option<&str>) -> AppResult<HeaderMap> {
        let mut headers = HeaderMap::new();
        if let Some(auth) = Self::basic_auth_header(username, password) {
            headers.insert(
                AUTHORIZATION,
                HeaderValue::from_str(&auth)
                    .map_err(|_| AppError::Internal("invalid WebDAV auth header".into()))?,
            );
        }
        if let Some(d) = depth {
            headers.insert(
                "Depth",
                HeaderValue::from_str(d)
                    .map_err(|_| AppError::Internal("invalid Depth header".into()))?,
            );
        }
        Ok(headers)
    }

    /// 安全拼接基础 WebDAV URL 与子相对路径（逐段百分号编码）。
    fn join_url(base_url: &str, rel_path: &str, trailing_slash: bool) -> AppResult<String> {
        let parsed = validate_server_url(base_url)?;
        let base = parsed.as_str().trim_end_matches('/');
        let clean = sanitize_rel_path(rel_path)?;
        if clean.is_empty() {
            return Ok(if trailing_slash {
                format!("{base}/")
            } else {
                base.to_string()
            });
        }
        let encoded_segs: Vec<String> = clean
            .split('/')
            .map(|seg| {
                url::form_urlencoded::byte_serialize(seg.as_bytes())
                    .collect::<String>()
                    .replace('+', "%20")
            })
            .collect();
        let joined = format!("{base}/{}", encoded_segs.join("/"));
        Ok(if trailing_slash {
            format!("{joined}/")
        } else {
            joined
        })
    }

    async fn propfind(
        &self,
        base_url: &str,
        rel_dir: &str,
        username: &str,
        password: &str,
        depth: &str,
    ) -> AppResult<Vec<DavEntry>> {
        let current_rel = sanitize_rel_path(rel_dir)?;
        let cache_key = (base_url.to_string(), current_rel.clone());
        if depth == "1" {
            let guard = self.dir_cache.read().await;
            if let Some((ts, cached)) = guard.get(&cache_key) {
                if ts.elapsed() < DAV_DIR_CACHE_TTL {
                    return Ok(cached.clone());
                }
            }
        }

        let target_url = Self::join_url(base_url, rel_dir, true)?;
        let base_parsed = validate_server_url(base_url)?;
        let base_path_prefix = percent_decode(base_parsed.path())
            .trim_matches('/')
            .to_string();

        let method = Method::from_bytes(b"PROPFIND")
            .map_err(|e| AppError::Internal(format!("invalid PROPFIND method: {e}")))?;
        let mut headers = Self::build_headers(username, password, Some(depth))?;
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/xml; charset=utf-8"),
        );

        let resp = self
            .http
            .request(method, &target_url)
            .headers(headers)
            .body(PROPFIND_BODY)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("WebDAV PROPFIND failed: {e}")))?;

        let status = resp.status().as_u16();
        if status == 401 || status == 403 {
            return Err(AppError::Unauthorized(
                "WebDAV authentication failed or access denied".into(),
            ));
        }
        if status == 404 {
            return Err(AppError::NotFound("WebDAV path not found".into()));
        }
        if !(200..300).contains(&status) {
            return Err(AppError::Upstream(format!(
                "WebDAV server returned HTTP {status}"
            )));
        }

        let xml = resp
            .text()
            .await
            .map_err(|e| AppError::Upstream(format!("failed reading WebDAV XML: {e}")))?;

        let mut entries = parse_multistatus_xml(&xml, &base_path_prefix);
        // 过滤掉 PROPFIND 返回的当前目录自身条目
        entries.retain(|e| e.rel_path != current_rel);
        if depth == "1" {
            let mut guard = self.dir_cache.write().await;
            if guard.len() > 512 {
                guard.retain(|_, (ts, _)| ts.elapsed() < DAV_DIR_CACHE_TTL);
            }
            guard.insert(cache_key, (Instant::now(), entries.clone()));
        }
        Ok(entries)
    }

    /// 按广度优先（BFS）递归扫描 WebDAV 目录；搜索模式下边扫描边匹配文件夹与视频，避免 500 条前置截断。
    async fn list_recursive_entries(
        &self,
        conn: &ServerConnection,
        start_dir: &str,
        max_depth: usize,
        search_tokens: Option<&[String]>,
    ) -> AppResult<Vec<DavEntry>> {
        let creds = Self::parse_creds(&conn.access_token);
        let is_search = search_tokens.map(|t| !t.is_empty()).unwrap_or(false);
        let max_results: usize = if is_search { 1500 } else { 500 };
        let max_dirs: usize = if is_search { 400 } else { 200 };
        let chunk_size: usize = if is_search { 8 } else { 4 };

        let mut out = Vec::new();
        let mut dirs_visited: usize = 0;
        let mut current_level: Vec<String> = vec![sanitize_rel_path(start_dir)?];

        for depth in 0..=max_depth {
            if current_level.is_empty() || out.len() >= max_results || dirs_visited >= max_dirs {
                break;
            }
            let mut next_level = Vec::new();
            for chunk in current_level.chunks(chunk_size) {
                let mut set = JoinSet::new();
                for dir in chunk {
                    if dirs_visited >= max_dirs {
                        break;
                    }
                    dirs_visited += 1;
                    let adapter = self.clone();
                    let base = conn.server.base_url.clone();
                    let u = creds.username.clone();
                    let p = creds.password.clone();
                    let d = dir.clone();
                    set.spawn(async move { adapter.propfind(&base, &d, &u, &p, "1").await });
                }
                while let Some(joined) = set.join_next().await {
                    let res = match joined {
                        Ok(r) => r,
                        Err(_) => continue,
                    };
                    let entries = match res {
                        Ok(v) => v,
                        Err(_) if depth > 0 => continue,
                        Err(e) => return Err(e),
                    };
                    for ent in entries {
                        if ent.is_dir {
                            if let Some(tokens) = search_tokens.filter(|t| !t.is_empty()) {
                                if matches_search_tokens(
                                    tokens,
                                    &[Some(ent.name.as_str()), Some(ent.rel_path.as_str())],
                                ) {
                                    out.push(ent.clone());
                                }
                            }
                            if depth < max_depth {
                                next_level.push(ent.rel_path);
                            }
                        } else if is_video_filename(&ent.name) {
                            if let Some(tokens) = search_tokens.filter(|t| !t.is_empty()) {
                                if matches_search_tokens(
                                    tokens,
                                    &[Some(ent.name.as_str()), Some(ent.rel_path.as_str())],
                                ) {
                                    out.push(ent);
                                }
                            } else {
                                out.push(ent);
                            }
                        }
                    }
                }
                if !is_search && out.len() >= max_results {
                    break;
                }
            }
            current_level = next_level;
        }
        Ok(out)
    }

    fn entry_to_media_item(
        server_id: Uuid,
        entry: &DavEntry,
        sibling_subs: Vec<SubtitleStream>,
    ) -> MediaItem {
        let ext_id = Self::encode_id(&entry.rel_path);
        let item_type = if entry.is_dir {
            MediaItemType::Folder
        } else {
            MediaItemType::Video
        };
        let media_sources = if entry.is_dir {
            Vec::new()
        } else {
            vec![build_inferred_media_source(&ext_id, entry, sibling_subs)]
        };

        MediaItem {
            server_id,
            server_type: MediaServerType::WebDav,
            external_id: ext_id,
            title: entry.name.clone(),
            original_title: None,
            item_type,
            overview: None,
            year: extract_year_from_name(&entry.name),
            rating: None,
            runtime_secs: None,
            resume_position_secs: None,
            watched: false,
            series_name: None,
            series_id: None,
            season_number: None,
            episode_number: None,
            genres: Vec::new(),
            has_poster: false,
            has_backdrop: false,
            file_path: Some(format!("/{}", entry.rel_path)),
            date_added: entry.modified_at,
            date_modified: entry.modified_at,
            media_sources,
        }
    }
}

#[async_trait]
impl MediaServerAdapter for WebDavAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            supports_username_password_auth: true,
            supports_api_key_auth: false,
            supports_pin_auth: false,
            supports_progress_reporting: false,
            supports_direct_stream: true,
            supports_external_subtitles: true,
            supports_folder_browsing: true,
            supports_item_edit: true,
            supports_item_delete: true,
        }
    }

    async fn validate_connection(&self, base_url: &str) -> AppResult<ServerInfo> {
        let parsed = validate_server_url(base_url)?;
        let _ = self.propfind(base_url, "", "", "", "0").await?;
        let host = parsed.host_str().unwrap_or("WebDAV").to_string();
        Ok(ServerInfo {
            external_id: format!("webdav-{}", host),
            name: format!("WebDAV ({host})"),
            version: "DAV/1".into(),
            server_type: MediaServerType::WebDav,
        })
    }

    async fn authenticate(
        &self,
        base_url: &str,
        _client_id: &str,
        creds: &AuthCredentials,
    ) -> AppResult<AuthResult> {
        let parsed = validate_server_url(base_url)?;
        let username = creds.username.clone().unwrap_or_default();
        let password = creds.password.clone().unwrap_or_default();

        // 使用 Depth:0 PROPFIND 校验路径可达性与账号密码
        let _ = self
            .propfind(base_url, "", &username, &password, "0")
            .await?;

        let host = parsed.host_str().unwrap_or("WebDAV").to_string();
        let token_json = serde_json::to_string(&WebDavCredsPayload {
            username: username.clone(),
            password,
        })
        .map_err(|e| AppError::Internal(e.to_string()))?;

        let user = if username.is_empty() {
            None
        } else {
            Some(ServerUser {
                external_id: username.clone(),
                username,
                is_admin: true,
            })
        };

        Ok(AuthResult {
            access_token: token_json,
            user,
            server_info: ServerInfo {
                external_id: format!("webdav-{}", host),
                name: format!("WebDAV ({host})"),
                version: "DAV/1".into(),
                server_type: MediaServerType::WebDav,
            },
        })
    }

    async fn get_server_info(&self, conn: &ServerConnection) -> AppResult<ServerInfo> {
        let creds = Self::parse_creds(&conn.access_token);
        let _ = self
            .propfind(
                &conn.server.base_url,
                "",
                &creds.username,
                &creds.password,
                "0",
            )
            .await?;
        Ok(ServerInfo {
            external_id: conn
                .server
                .external_server_id
                .clone()
                .unwrap_or_else(|| "webdav".into()),
            name: conn.server.name.clone(),
            version: "DAV/1".into(),
            server_type: MediaServerType::WebDav,
        })
    }

    async fn get_current_user(&self, conn: &ServerConnection) -> AppResult<Option<ServerUser>> {
        Ok(conn.server.username.clone().map(|u| ServerUser {
            external_id: u.clone(),
            username: u,
            is_admin: true,
        }))
    }

    async fn list_libraries(&self, conn: &ServerConnection) -> AppResult<Vec<Library>> {
        let creds = Self::parse_creds(&conn.access_token);
        let entries = self
            .propfind(
                &conn.server.base_url,
                "",
                &creds.username,
                &creds.password,
                "1",
            )
            .await?;

        let mut libs = vec![Library {
            server_id: conn.server.id,
            server_type: MediaServerType::WebDav,
            external_id: "root".into(),
            name: conn.server.name.clone(),
            collection_type: "webdav".into(),
            item_count: Some(entries.len() as u64),
            has_image: false,
        }];

        for ent in entries.into_iter().filter(|e| e.is_dir) {
            libs.push(Library {
                server_id: conn.server.id,
                server_type: MediaServerType::WebDav,
                external_id: Self::encode_id(&ent.rel_path),
                name: ent.name,
                collection_type: "folder".into(),
                item_count: None,
                has_image: false,
            });
        }

        Ok(libs)
    }

    async fn list_media_items(
        &self,
        conn: &ServerConnection,
        query: &MediaQuery,
    ) -> AppResult<MediaListPage> {
        if query.resume_only {
            return Ok(MediaListPage {
                items: Vec::new(),
                total_count: 0,
            });
        }

        let creds = Self::parse_creds(&conn.access_token);
        let base_dir = match query.parent_id.as_deref().or(query.library_id.as_deref()) {
            Some(id) if !id.is_empty() && id != "root" => Self::decode_id(id)?,
            _ => String::new(),
        };
        let search_tokens = query
            .search
            .as_deref()
            .map(split_search_tokens)
            .unwrap_or_default();
        let has_search = !search_tokens.is_empty();

        let mut items: Vec<MediaItem> = if query.folder_mode && !has_search {
            let entries = self
                .propfind(
                    &conn.server.base_url,
                    &base_dir,
                    &creds.username,
                    &creds.password,
                    "1",
                )
                .await?;
            entries
                .iter()
                .filter(|e| e.is_dir || is_video_filename(&e.name))
                .map(|e| Self::entry_to_media_item(conn.server.id, e, Vec::new()))
                .collect()
        } else if has_search {
            let entries = self
                .list_recursive_entries(conn, &base_dir, 4, Some(&search_tokens))
                .await?;
            entries
                .iter()
                .map(|e| Self::entry_to_media_item(conn.server.id, e, Vec::new()))
                .collect()
        } else {
            let entries = self
                .list_recursive_entries(conn, &base_dir, 3, None)
                .await?;
            entries
                .iter()
                .map(|e| Self::entry_to_media_item(conn.server.id, e, Vec::new()))
                .collect()
        };

        let sort_by = query.sort_by.unwrap_or(if query.latest_only {
            MediaSortBy::DateModified
        } else {
            MediaSortBy::Title
        });
        let sort_order = query.sort_order.unwrap_or(if query.latest_only {
            SortOrder::Desc
        } else {
            SortOrder::Asc
        });
        sort_media_items(
            &mut items,
            sort_by,
            sort_order,
            query.folder_mode || has_search,
        );

        let total = items.len() as u64;
        let start = query.start_index as usize;
        let limit = if query.limit == 0 {
            60
        } else {
            query.limit.min(200) as usize
        };
        let page_items = items.into_iter().skip(start).take(limit).collect();

        Ok(MediaListPage {
            items: page_items,
            total_count: total,
        })
    }

    async fn get_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<MediaItem> {
        let rel_path = Self::decode_id(external_item_id)?;
        if rel_path.is_empty() {
            return Err(AppError::NotFound(
                "cannot inspect WebDAV root as media item".into(),
            ));
        }
        let creds = Self::parse_creds(&conn.access_token);
        let parent_dir = parent_rel_path(&rel_path);
        let entries = self
            .propfind(
                &conn.server.base_url,
                &parent_dir,
                &creds.username,
                &creds.password,
                "1",
            )
            .await?;

        let target = entries
            .iter()
            .find(|e| e.rel_path == rel_path)
            .ok_or_else(|| AppError::NotFound(format!("WebDAV item '{rel_path}' not found")))?;

        let subs = collect_sibling_subtitles(target, &entries);
        Ok(Self::entry_to_media_item(conn.server.id, target, subs))
    }

    fn resolve_direct_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        _source: &MediaSource,
    ) -> AppResult<ResolvedUpstreamStream> {
        let rel_path = Self::decode_id(external_item_id)?;
        let url = Self::join_url(&conn.server.base_url, &rel_path, false)?;
        let creds = Self::parse_creds(&conn.access_token);
        let mut headers = Vec::new();
        if let Some(auth) = Self::basic_auth_header(&creds.username, &creds.password) {
            headers.push(("Authorization".into(), auth));
        }
        Ok(ResolvedUpstreamStream { url, headers })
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
        let Some(sub_rel) = sub.external_path.as_deref() else {
            return Ok(None);
        };
        let url = Self::join_url(&conn.server.base_url, sub_rel, false)?;
        let creds = Self::parse_creds(&conn.access_token);
        let mut headers = Vec::new();
        if let Some(auth) = Self::basic_auth_header(&creds.username, &creds.password) {
            headers.push(("Authorization".into(), auth));
        }
        Ok(Some(ResolvedUpstreamStream { url, headers }))
    }

    fn resolve_image_url(
        &self,
        _conn: &ServerConnection,
        _external_item_id: &str,
        _kind: ImageKind,
    ) -> AppResult<ResolvedUpstreamStream> {
        Err(AppError::NotFound(
            "WebDAV does not provide poster images".into(),
        ))
    }

    async fn report_playback_started(
        &self,
        _conn: &ServerConnection,
        _report: &PlaybackReport,
    ) -> AppResult<()> {
        Ok(())
    }

    async fn report_playback_progress(
        &self,
        _conn: &ServerConnection,
        _report: &PlaybackReport,
    ) -> AppResult<()> {
        Ok(())
    }

    async fn report_playback_stopped(
        &self,
        _conn: &ServerConnection,
        _report: &PlaybackReport,
    ) -> AppResult<()> {
        Ok(())
    }

    async fn update_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        update: &UpdateMediaItemMetadata,
    ) -> AppResult<MediaItem> {
        let Some(new_title) = update
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return self.get_media_item(conn, external_item_id).await;
        };
        if new_title.contains('/') || new_title.contains('\\') || new_title.contains("..") {
            return Err(AppError::BadRequest(
                "invalid WebDAV target filename".into(),
            ));
        }
        let rel_path = Self::decode_id(external_item_id)?;
        let parent = parent_rel_path(&rel_path);
        let new_rel = if parent.is_empty() {
            new_title.to_string()
        } else {
            format!("{parent}/{new_title}")
        };
        let src_url = Self::join_url(&conn.server.base_url, &rel_path, false)?;
        let dst_url = Self::join_url(&conn.server.base_url, &new_rel, false)?;

        let creds = Self::parse_creds(&conn.access_token);
        let method = Method::from_bytes(b"MOVE")
            .map_err(|e| AppError::Internal(format!("invalid MOVE method: {e}")))?;
        let mut headers = Self::build_headers(&creds.username, &creds.password, None)?;
        headers.insert(
            "Destination",
            HeaderValue::from_str(&dst_url)
                .map_err(|_| AppError::Internal("invalid Destination header".into()))?,
        );
        headers.insert("Overwrite", HeaderValue::from_static("F"));

        let resp = self
            .http
            .request(method, &src_url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("WebDAV MOVE failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "WebDAV rename returned HTTP {}",
                resp.status()
            )));
        }
        let new_id = Self::encode_id(&new_rel);
        self.invalidate_cache(&conn.server.base_url).await;
        self.get_media_item(conn, &new_id).await
    }

    async fn delete_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<()> {
        let rel_path = Self::decode_id(external_item_id)?;
        if rel_path.is_empty() {
            return Err(AppError::BadRequest("cannot delete WebDAV root".into()));
        }
        let url = Self::join_url(&conn.server.base_url, &rel_path, false)?;
        let creds = Self::parse_creds(&conn.access_token);
        let headers = Self::build_headers(&creds.username, &creds.password, None)?;
        let resp = self
            .http
            .delete(&url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| AppError::Upstream(format!("WebDAV DELETE failed: {e}")))?;

        if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
            return Err(AppError::Unauthorized(
                "WebDAV server denied delete permission".into(),
            ));
        }
        if !resp.status().is_success() {
            return Err(AppError::Upstream(format!(
                "WebDAV delete returned HTTP {}",
                resp.status()
            )));
        }
        self.invalidate_cache(&conn.server.base_url).await;
        Ok(())
    }

    async fn refresh_library(
        &self,
        conn: &ServerConnection,
        _library_id: Option<&str>,
    ) -> AppResult<()> {
        self.invalidate_cache(&conn.server.base_url).await;
        Ok(())
    }
}

fn sanitize_rel_path(raw: &str) -> AppResult<String> {
    if raw.contains('\0') || raw.contains('\\') {
        return Err(AppError::BadRequest(
            "invalid characters in WebDAV path".into(),
        ));
    }
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let mut clean = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(AppError::SecurityViolation("path traversal blocked".into()));
        }
        clean.push(seg);
    }
    Ok(clean.join("/"))
}

fn parent_rel_path(rel: &str) -> String {
    match rel.rsplit_once('/') {
        Some((p, _)) => p.to_string(),
        None => String::new(),
    }
}

fn is_video_filename(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ts" | "m2ts" | "flv" | "wmv"
    )
}

fn is_subtitle_filename(name: &str) -> Option<&'static str> {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "vtt" => Some("webvtt"),
        "srt" => Some("subrip"),
        "ass" => Some("ass"),
        "ssa" => Some("ssa"),
        _ => None,
    }
}

fn collect_sibling_subtitles(target: &DavEntry, siblings: &[DavEntry]) -> Vec<SubtitleStream> {
    let stem = target
        .name
        .rsplit_once('.')
        .map(|(s, _)| s.to_lowercase())
        .unwrap_or_else(|| target.name.to_lowercase());
    let mut subs = Vec::new();
    let mut idx = 100;
    for sib in siblings {
        if sib.is_dir {
            continue;
        }
        if let Some(codec) = is_subtitle_filename(&sib.name) {
            let lower = sib.name.to_lowercase();
            let matches_stem = lower.starts_with(&stem);
            subs.push(SubtitleStream {
                index: idx,
                codec: codec.into(),
                language: None,
                title: Some(sib.name.clone()),
                is_default: matches_stem && subs.is_empty(),
                is_forced: false,
                is_external: true,
                is_text_based: true,
                external_path: Some(sib.rel_path.clone()),
            });
            idx += 1;
        }
    }
    subs
}

fn build_inferred_media_source(
    ext_id: &str,
    entry: &DavEntry,
    subtitle_streams: Vec<SubtitleStream>,
) -> MediaSource {
    let container = entry
        .name
        .rsplit('.')
        .next()
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let default_vcodec = match container.as_str() {
        "webm" => "vp9",
        _ => "h264",
    };
    let default_acodec = match container.as_str() {
        "webm" => "opus",
        _ => "aac",
    };
    MediaSource {
        external_id: ext_id.to_string(),
        name: Some(entry.name.clone()),
        container,
        size_bytes: entry.size_bytes,
        bitrate_bps: None,
        duration_secs: None,
        supports_direct_play: true,
        streams: Vec::new(),
        video_streams: vec![VideoStream {
            index: 0,
            codec: default_vcodec.into(),
            profile: None,
            width: 1920,
            height: 1080,
            frame_rate: None,
            bitrate_bps: None,
            bit_depth: None,
            color_space: None,
            color_transfer: None,
            is_hdr: false,
            is_default: true,
        }],
        audio_streams: vec![AudioStream {
            index: 1,
            codec: default_acodec.into(),
            channels: Some(2),
            sample_rate: None,
            bitrate_bps: None,
            language: None,
            title: None,
            is_default: true,
        }],
        subtitle_streams,
        direct_stream_path: Some(entry.rel_path.clone()),
    }
}

fn extract_year_from_name(name: &str) -> Option<i32> {
    for tok in name.split(|c: char| !c.is_ascii_digit()) {
        if tok.len() == 4 {
            if let Ok(y) = tok.parse::<i32>() {
                if (1920..=2035).contains(&y) {
                    return Some(y);
                }
            }
        }
    }
    None
}

/// 轻量级、兼容任意 XML 命名空间前缀（D:/d:/dav:/无前缀）的 WebDAV Multi-Status 解析器。
fn parse_multistatus_xml(xml: &str, base_path_prefix: &str) -> Vec<DavEntry> {
    let mut entries = Vec::new();
    for block in extract_tag_blocks(xml, "response") {
        let Some(href_raw) = extract_tag_text(&block, "href") else {
            continue;
        };
        let href_path = if href_raw.starts_with("http://") || href_raw.starts_with("https://") {
            Url::parse(&href_raw)
                .map(|u| u.path().to_string())
                .unwrap_or_else(|_| href_raw.clone())
        } else {
            href_raw.clone()
        };
        let decoded = percent_decode(&href_path);
        let trimmed = decoded.trim_matches('/');

        let rel_path = if !base_path_prefix.is_empty() {
            if trimmed == base_path_prefix {
                String::new()
            } else if let Some(rest) = trimmed.strip_prefix(&format!("{base_path_prefix}/")) {
                rest.to_string()
            } else {
                trimmed.to_string()
            }
        } else {
            trimmed.to_string()
        };

        let is_dir = has_collection_tag(&block) || href_path.ends_with('/');
        let name = extract_tag_text(&block, "displayname")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| rel_path.rsplit('/').next().map(str::to_string))
            .unwrap_or_else(|| "Root".into());
        let size_bytes =
            extract_tag_text(&block, "getcontentlength").and_then(|s| s.trim().parse::<u64>().ok());
        let modified_at = extract_tag_text(&block, "getlastmodified")
            .and_then(|s| DateTime::parse_from_rfc2822(s.trim()).ok())
            .map(|dt| dt.with_timezone(&Utc));

        entries.push(DavEntry {
            name: xml_unescape(name.trim()),
            rel_path,
            is_dir,
            size_bytes,
            modified_at,
        });
    }
    entries
}

fn extract_tag_blocks(xml: &str, local_name: &str) -> Vec<String> {
    let mut results = Vec::new();
    let lower = xml.to_ascii_lowercase();
    let needle = local_name.to_ascii_lowercase();
    let mut cursor = 0;

    while let Some(open_pos) = find_open_tag(&lower, &needle, cursor) {
        let Some(gt_rel) = lower[open_pos..].find('>') else {
            break;
        };
        let content_start = open_pos + gt_rel + 1;
        if let Some(close_pos) = find_close_tag(&lower, &needle, content_start) {
            results.push(xml[content_start..close_pos].to_string());
            if let Some(end_gt) = lower[close_pos..].find('>') {
                cursor = close_pos + end_gt + 1;
            } else {
                break;
            }
        } else {
            break;
        }
    }
    results
}

fn extract_tag_text(xml: &str, local_name: &str) -> Option<String> {
    extract_tag_blocks(xml, local_name)
        .into_iter()
        .next()
        .map(|s| xml_unescape(s.trim()))
}

fn has_collection_tag(xml: &str) -> bool {
    let lower = xml.to_ascii_lowercase();
    find_open_tag(&lower, "collection", 0).is_some()
}

fn find_open_tag(lower: &str, local_name: &str, start: usize) -> Option<usize> {
    let bytes = lower.as_bytes();
    let mut idx = start;
    while let Some(rel) = lower[idx..].find('<') {
        let pos = idx + rel;
        let rest = &lower[pos + 1..];
        if rest.starts_with('/') || rest.starts_with('!') || rest.starts_with('?') {
            idx = pos + 1;
            continue;
        }
        // 取标签名（允许带命名空间前缀如 d:response）
        let tag_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
            .unwrap_or(rest.len());
        let full_tag = &rest[..tag_end];
        let local = full_tag.rsplit(':').next().unwrap_or(full_tag);
        if local == local_name && pos < bytes.len() {
            return Some(pos);
        }
        idx = pos + 1;
    }
    None
}

fn find_close_tag(lower: &str, local_name: &str, start: usize) -> Option<usize> {
    let mut idx = start;
    while let Some(rel) = lower[idx..].find("</") {
        let pos = idx + rel;
        let rest = &lower[pos + 2..];
        let tag_end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '>')
            .unwrap_or(rest.len());
        let full_tag = &rest[..tag_end];
        let local = full_tag.rsplit(':').next().unwrap_or(full_tag);
        if local == local_name {
            return Some(pos);
        }
        idx = pos + 2;
    }
    None
}

fn xml_unescape(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex_str, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        http::{Request, StatusCode},
        response::IntoResponse,
        routing::any,
        Router,
    };
    use smp_core::MediaServer;

    #[tokio::test]
    async fn webdav_adapter_mock_propfind_sort_and_subtitles() {
        let app = Router::new().fallback(
            any(|req: Request<axum::body::Body>| async move {
                let method = req.method().as_str().to_string();
                let path = req.uri().path().to_string();
                if method == "PROPFIND" {
                    let body = if path.contains("Movies") {
                        r#"<?xml version="1.0" encoding="utf-8"?>
                        <D:multistatus xmlns:D="DAV:">
                          <D:response>
                            <D:href>/dav/Movies/</D:href>
                            <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
                          </D:response>
                          <D:response>
                            <D:href>/dav/Movies/Alpha.2024.mp4</D:href>
                            <D:propstat><D:prop>
                              <D:displayname>Alpha.2024.mp4</D:displayname>
                              <D:getcontentlength>1048576</D:getcontentlength>
                              <D:getlastmodified>Mon, 01 Jan 2024 10:00:00 GMT</D:getlastmodified>
                            </D:prop></D:propstat>
                          </D:response>
                          <D:response>
                            <D:href>/dav/Movies/Alpha.2024.srt</D:href>
                            <D:propstat><D:prop>
                              <D:displayname>Alpha.2024.srt</D:displayname>
                              <D:getcontentlength>2048</D:getcontentlength>
                            </D:prop></D:propstat>
                          </D:response>
                          <D:response>
                            <D:href>/dav/Movies/Beta.2025.mkv</D:href>
                            <D:propstat><D:prop>
                              <D:displayname>Beta.2025.mkv</D:displayname>
                              <D:getcontentlength>2097152</D:getcontentlength>
                              <D:getlastmodified>Wed, 05 Feb 2025 12:00:00 GMT</D:getlastmodified>
                            </D:prop></D:propstat>
                          </D:response>
                        </D:multistatus>"#
                    } else {
                        r#"<?xml version="1.0" encoding="utf-8"?>
                        <D:multistatus xmlns:D="DAV:">
                          <D:response>
                            <D:href>/dav/</D:href>
                            <D:propstat><D:prop><D:resourcetype><D:collection/></D:resourcetype></D:prop></D:propstat>
                          </D:response>
                          <D:response>
                            <D:href>/dav/Movies/</D:href>
                            <D:propstat><D:prop>
                              <D:displayname>Movies</D:displayname>
                              <D:resourcetype><D:collection/></D:resourcetype>
                            </D:prop></D:propstat>
                          </D:response>
                        </D:multistatus>"#
                    };
                    return (StatusCode::MULTI_STATUS, body).into_response();
                }
                if method == "DELETE" {
                    return StatusCode::NO_CONTENT.into_response();
                }
                StatusCode::OK.into_response()
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let base = format!("http://{addr}/dav");
        let adapter = WebDavAdapter::new().unwrap();
        let auth = adapter
            .authenticate(
                &base,
                "cid-dav",
                &AuthCredentials {
                    username: Some("admin".into()),
                    password: Some("pass".into()),
                    api_key: None,
                    access_token: None,
                    domain: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(auth.server_info.server_type, MediaServerType::WebDav);

        let conn = ServerConnection {
            server: MediaServer {
                id: Uuid::new_v4(),
                name: "NAS WebDAV".into(),
                server_type: MediaServerType::WebDav,
                base_url: base,
                external_server_id: Some(auth.server_info.external_id),
                server_version: Some("DAV/1".into()),
                user_id: None,
                username: Some("admin".into()),
                created_at: Utc::now(),
                updated_at: Utc::now(),
            },
            access_token: auth.access_token,
            client_id: "cid-dav".into(),
        };

        let libs = adapter.list_libraries(&conn).await.unwrap();
        assert_eq!(libs.len(), 2);

        let page = adapter
            .list_media_items(
                &conn,
                &MediaQuery {
                    sort_by: Some(MediaSortBy::DateModified),
                    sort_order: Some(SortOrder::Desc),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[0].title, "Beta.2025.mkv");
        assert_eq!(page.items[1].title, "Alpha.2024.mp4");

        let detail = adapter
            .get_media_item(&conn, &page.items[1].external_id)
            .await
            .unwrap();
        assert_eq!(detail.media_sources[0].subtitle_streams.len(), 1);
        assert_eq!(detail.media_sources[0].subtitle_streams[0].codec, "subrip");

        adapter
            .delete_media_item(&conn, &page.items[0].external_id)
            .await
            .unwrap();
    }
}
