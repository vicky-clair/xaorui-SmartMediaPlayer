//! Samba (SMB2/SMB3) 独立媒体源适配器（ADR-0003，与 Emby/Jellyfin/Plex/WebDAV 严格隔离）。
//! 在非 root 容器内通过 Debian 标准 `smbclient` 命令行（结构化参数 + 0600 临时凭据文件）实现
//! 无特权 SMB 共享浏览、重命名、删除、外挂字幕读取及流式媒体转发。

use async_trait::async_trait;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64_URL, Engine};
use chrono::{DateTime, NaiveDateTime, Utc};
use serde::{Deserialize, Serialize};
use smp_adapters::{
    infer_codecs_from_filename, is_supported_video_filename, matches_search_tokens,
    sort_media_items, split_search_tokens, AuthCredentials, AuthResult, ImageKind, MediaListPage,
    MediaQuery, MediaServerAdapter, PlaybackReport, ResolvedUpstreamStream,
};
use smp_core::{
    validate_smb_url, AdapterCapabilities, AppError, AppResult, AudioStream, Library, MediaItem,
    MediaItemType, MediaServerType, MediaSortBy, MediaSource, ParsedSmbTarget, ServerConnection,
    ServerInfo, ServerUser, SortOrder, SubtitleStream, UpdateMediaItemMetadata, VideoStream,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};
use tokio::sync::RwLock;
use tokio::task::JoinSet;
use uuid::Uuid;

/// Samba 目录列表内存缓存 TTL（秒）；点击刷新或执行改名/删除时会立即失效。
const SMB_DIR_CACHE_TTL: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SmbCredsPayload {
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    domain: String,
}

#[derive(Debug, Clone)]
pub struct SmbEntry {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
}

/// 进程级 0600 临时 SMB 凭据文件守卫，Drop 时自动清理，杜绝密码进入命令行参数。
pub struct TempAuthFile {
    path: PathBuf,
}

impl TempAuthFile {
    async fn create(creds: &SmbCredsPayload) -> AppResult<Self> {
        let filename = format!("smp-smb-{}.auth", Uuid::new_v4());
        let path = std::env::temp_dir().join(filename);
        let mut content = String::new();
        content.push_str(&format!(
            "username={}\n",
            creds.username.replace(['\r', '\n'], "")
        ));
        content.push_str(&format!(
            "password={}\n",
            creds.password.replace(['\r', '\n'], "")
        ));
        if !creds.domain.trim().is_empty() {
            content.push_str(&format!(
                "domain={}\n",
                creds.domain.replace(['\r', '\n'], "")
            ));
        }
        use tokio::io::AsyncWriteExt;

        let mut opts = tokio::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&path)
            .await
            .map_err(|e| AppError::Internal(format!("failed creating temp SMB authfile: {e}")))?;
        file.write_all(content.as_bytes())
            .await
            .map_err(|e| AppError::Internal(format!("failed writing temp SMB authfile: {e}")))?;
        file.flush()
            .await
            .map_err(|e| AppError::Internal(format!("failed flushing temp SMB authfile: {e}")))?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TempAuthFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// 已启动的 SMB 流式读取句柄（持有子进程与临时认证文件，防止提前清理）。
pub struct SmbStreamProcess {
    pub child: Child,
    pub _auth_guard: Option<TempAuthFile>,
}

type SmbDirCache = Arc<RwLock<HashMap<(String, String), (Instant, Vec<SmbEntry>)>>>;

#[derive(Clone, Default)]
pub struct SambaAdapter {
    dir_cache: SmbDirCache,
}

impl SambaAdapter {
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            dir_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// 清除指定 Samba 服务器的所有目录缓存（在手动刷新或改名/删除后调用）。
    async fn invalidate_cache(&self, base_url: &str) {
        let mut guard = self.dir_cache.write().await;
        guard.retain(|(b, _), _| b != base_url);
    }

    pub fn encode_id(rel_path: &str) -> String {
        B64_URL.encode(rel_path.trim_matches('/').as_bytes())
    }

    pub fn decode_id(external_id: &str) -> AppResult<String> {
        if external_id == "root" || external_id.is_empty() {
            return Ok(String::new());
        }
        let raw = B64_URL
            .decode(external_id)
            .map_err(|_| AppError::BadRequest("invalid Samba item identifier".into()))?;
        let s = String::from_utf8(raw)
            .map_err(|_| AppError::BadRequest("Samba item identifier is not UTF-8".into()))?;
        sanitize_smb_rel_path(&s)
    }

    fn parse_creds(token: &str) -> SmbCredsPayload {
        if token.trim().is_empty() {
            return SmbCredsPayload::default();
        }
        serde_json::from_str(token).unwrap_or_default()
    }

    fn full_share_subpath(target: &ParsedSmbTarget, rel_path: &str) -> AppResult<String> {
        let clean = sanitize_smb_rel_path(rel_path)?;
        match (target.base_subpath.is_empty(), clean.is_empty()) {
            (true, true) => Ok(String::new()),
            (true, false) => Ok(clean),
            (false, true) => Ok(target.base_subpath.clone()),
            (false, false) => Ok(format!("{}/{}", target.base_subpath, clean)),
        }
    }

    /// 在拉起 `smbclient` 前在 Rust 侧执行与 `SafeDnsResolver` 同规则的 DNS 预解析，
    /// 并通过 `-I <ip>` 固定连接已校验的 IP，阻断 `smbclient` 侧 DNS 重绑定（GFR-011）。
    async fn resolve_safe_smb_ip(target: &ParsedSmbTarget) -> AppResult<std::net::IpAddr> {
        let clean = target
            .host
            .trim_end_matches('.')
            .trim_matches(|c| c == '[' || c == ']')
            .to_ascii_lowercase();
        if clean == "metadata" || clean == "metadata.google.internal" {
            return Err(AppError::SecurityViolation(
                "cloud metadata hostnames are blocked for Samba".into(),
            ));
        }
        if let Ok(ip) = clean.parse::<std::net::IpAddr>() {
            let checked = smp_adapters::filter_resolved_addrs(vec![std::net::SocketAddr::new(
                ip,
                target.port,
            )])
            .map_err(|e| AppError::SecurityViolation(e.to_string()))?;
            return Ok(checked[0].ip());
        }
        let resolved: Vec<std::net::SocketAddr> =
            tokio::net::lookup_host((clean.as_str(), target.port))
                .await
                .map_err(|e| AppError::Upstream(format!("Samba DNS lookup failed: {e}")))?
                .collect();
        let checked = smp_adapters::filter_resolved_addrs(resolved)
            .map_err(|e| AppError::SecurityViolation(e.to_string()))?;
        Ok(checked[0].ip())
    }

    fn build_smbclient_base_args(
        target: &ParsedSmbTarget,
        resolved_ip: std::net::IpAddr,
        auth_file: Option<&TempAuthFile>,
    ) -> Vec<String> {
        let mut args = vec![
            format!("//{}/{}", target.host, target.share),
            "-I".into(),
            resolved_ip.to_string(),
            "-p".into(),
            target.port.to_string(),
            "--option=client min protocol=SMB2".into(),
        ];
        match auth_file {
            Some(af) => {
                args.push("-A".into());
                args.push(af.path().to_string_lossy().into_owned());
            }
            None => {
                args.push("-N".into());
            }
        }
        args
    }

    async fn run_smb_cmd(
        target: &ParsedSmbTarget,
        creds: &SmbCredsPayload,
        subcmd: &str,
    ) -> AppResult<String> {
        Self::run_smb_cmd_in_dir(target, creds, None, subcmd).await
    }

    /// 执行 smbclient 命令；若传入 `dir`，则通过原生 `-D <目录>` 参数直接定位工作目录，
    /// 彻底避免目录名中包含 `;`（如 `&amp;`）时被 `-c "cd ...; ls"` 截断并误列出根目录的递归爆炸。
    /// 使用 `.kill_on_drop(true)` + `.spawn()` 确保超时或取消时绝不遗留孤儿 `smbclient` 进程（GFR-009）。
    async fn run_smb_cmd_in_dir(
        target: &ParsedSmbTarget,
        creds: &SmbCredsPayload,
        dir: Option<&str>,
        subcmd: &str,
    ) -> AppResult<String> {
        let resolved_ip = Self::resolve_safe_smb_ip(target).await?;
        let auth_guard = if creds.username.is_empty() && creds.password.is_empty() {
            None
        } else {
            Some(TempAuthFile::create(creds).await?)
        };

        let mut args = Self::build_smbclient_base_args(target, resolved_ip, auth_guard.as_ref());
        if let Some(d) = dir.filter(|s| !s.is_empty()) {
            args.push("-D".into());
            args.push(d.to_string());
        }
        args.push("-c".into());
        args.push(subcmd.to_string());

        let child = Command::new("smbclient")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                AppError::Upstream(format!(
                    "failed to invoke smbclient (is smbclient installed?): {e}"
                ))
            })?;

        let output = tokio::time::timeout(Duration::from_secs(20), child.wait_with_output())
            .await
            .map_err(|_| AppError::Upstream("Samba command timed out".into()))?
            .map_err(|e| AppError::Upstream(format!("smbclient wait failed: {e}")))?;

        drop(auth_guard);

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        if !output.status.success() {
            let combined = format!("{stdout} {stderr}");
            if combined.contains("NT_STATUS_LOGON_FAILURE")
                || combined.contains("NT_STATUS_ACCESS_DENIED")
            {
                return Err(AppError::Unauthorized(
                    "Samba authentication failed or access denied".into(),
                ));
            }
            if combined.contains("NT_STATUS_OBJECT_NAME_NOT_FOUND")
                || combined.contains("NT_STATUS_NO_SUCH_FILE")
            {
                return Err(AppError::NotFound("Samba path or share not found".into()));
            }
            let detail = stderr
                .lines()
                .chain(stdout.lines())
                .find(|l| !l.trim().is_empty())
                .unwrap_or("smbclient command failed");
            return Err(AppError::Upstream(format!("Samba error: {detail}")));
        }

        Ok(stdout)
    }

    async fn list_dir(
        &self,
        base_url: &str,
        creds: &SmbCredsPayload,
        rel_dir: &str,
    ) -> AppResult<Vec<SmbEntry>> {
        let target = validate_smb_url(base_url)?;
        let full_sub = Self::full_share_subpath(&target, rel_dir)?;
        let clean_rel = sanitize_smb_rel_path(rel_dir)?;

        let cache_key = (base_url.to_string(), clean_rel.clone());
        {
            let guard = self.dir_cache.read().await;
            if let Some((ts, cached)) = guard.get(&cache_key) {
                if ts.elapsed() < SMB_DIR_CACHE_TTL {
                    return Ok(cached.clone());
                }
            }
        }

        let win_dir = if full_sub.is_empty() {
            None
        } else {
            Some(full_sub.replace('/', "\\"))
        };

        let stdout = Self::run_smb_cmd_in_dir(&target, creds, win_dir.as_deref(), "ls").await?;
        let parsed = parse_smb_ls_output(&stdout, &clean_rel);

        {
            let mut guard = self.dir_cache.write().await;
            if guard.len() > 512 {
                guard.retain(|_, (ts, _)| ts.elapsed() < SMB_DIR_CACHE_TTL);
            }
            guard.insert(cache_key, (Instant::now(), parsed.clone()));
        }

        Ok(parsed)
    }

    /// 打开 SMB 远端文件的流式读取子进程，供 HTTP Direct Play 代理与内部转码桥接使用。
    pub async fn open_file_stream(
        &self,
        conn: &ServerConnection,
        rel_path: &str,
    ) -> AppResult<SmbStreamProcess> {
        let target = validate_smb_url(&conn.server.base_url)?;
        let creds = Self::parse_creds(&conn.access_token);
        let full_sub = Self::full_share_subpath(&target, rel_path)?;
        if full_sub.is_empty() {
            return Err(AppError::BadRequest("cannot stream SMB share root".into()));
        }

        let resolved_ip = Self::resolve_safe_smb_ip(&target).await?;
        let auth_guard = if creds.username.is_empty() && creds.password.is_empty() {
            None
        } else {
            Some(TempAuthFile::create(&creds).await?)
        };

        let mut args = Self::build_smbclient_base_args(&target, resolved_ip, auth_guard.as_ref());
        let file_arg = match full_sub.rsplit_once('/') {
            Some((dir_part, file_part)) if !dir_part.is_empty() => {
                args.push("-D".into());
                args.push(dir_part.replace('/', "\\"));
                file_part.to_string()
            }
            _ => full_sub.replace('/', "\\"),
        };
        args.push("-c".into());
        args.push(format!("get \"{file_arg}\" -"));

        let child = Command::new("smbclient")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| AppError::Upstream(format!("failed starting smbclient stream: {e}")))?;

        Ok(SmbStreamProcess {
            child,
            _auth_guard: auth_guard,
        })
    }

    /// 读取 SMB 上的小型文本文件（例如外挂 .vtt / .srt / .ass 字幕）。
    pub async fn read_small_file(
        &self,
        conn: &ServerConnection,
        rel_path: &str,
    ) -> AppResult<Vec<u8>> {
        let proc = self.open_file_stream(conn, rel_path).await?;
        let out = tokio::time::timeout(Duration::from_secs(20), proc.child.wait_with_output())
            .await
            .map_err(|_| AppError::Upstream("timed out reading SMB subtitle".into()))?
            .map_err(|e| AppError::Upstream(format!("failed reading SMB file: {e}")))?;
        if !out.status.success() {
            return Err(AppError::NotFound("failed to fetch SMB file".into()));
        }
        Ok(out.stdout)
    }

    /// 按广度优先（BFS）递归扫描目录。
    /// - 当提供 `search_tokens` 时：边遍历边做多关键词匹配（同时命中文件夹名与视频文件路径），
    ///   绝不在过滤前因单目录文件过多而提前截断，确保所有同级/深层文件夹均能被搜到。
    /// - 未提供 `search_tokens` 时：收集视频文件，最多 500 条用于快速浏览。
    async fn list_recursive_entries(
        &self,
        conn: &ServerConnection,
        start_dir: &str,
        max_depth: usize,
        search_tokens: Option<&[String]>,
    ) -> AppResult<Vec<SmbEntry>> {
        let creds = Self::parse_creds(&conn.access_token);
        let is_search = search_tokens.map(|t| !t.is_empty()).unwrap_or(false);
        let max_results: usize = if is_search { 1500 } else { 500 };
        let max_dirs: usize = if is_search { 400 } else { 200 };
        let chunk_size: usize = if is_search { 8 } else { 4 };

        let mut out = Vec::new();
        let mut dirs_visited: usize = 0;
        let mut current_level: Vec<String> = vec![sanitize_smb_rel_path(start_dir)?];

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
                    let c = creds.clone();
                    let d = dir.clone();
                    set.spawn(async move { adapter.list_dir(&base, &c, &d).await });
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
        entry: &SmbEntry,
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
            server_type: MediaServerType::Samba,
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
impl MediaServerAdapter for SambaAdapter {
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
        let target = validate_smb_url(base_url)?;
        let _ = self
            .list_dir(base_url, &SmbCredsPayload::default(), "")
            .await?;
        Ok(ServerInfo {
            external_id: format!("smb-{}-{}", target.host, target.share),
            name: format!("SMB {}/{}", target.host, target.share),
            version: "SMB2/3".into(),
            server_type: MediaServerType::Samba,
        })
    }

    async fn authenticate(
        &self,
        base_url: &str,
        _client_id: &str,
        creds: &AuthCredentials,
    ) -> AppResult<AuthResult> {
        let target = validate_smb_url(base_url)?;
        let payload = SmbCredsPayload {
            username: creds.username.clone().unwrap_or_default(),
            password: creds.password.clone().unwrap_or_default(),
            domain: creds.domain.clone().unwrap_or_default(),
        };

        let _ = self.list_dir(base_url, &payload, "").await?;

        let token_json =
            serde_json::to_string(&payload).map_err(|e| AppError::Internal(e.to_string()))?;
        let user = if payload.username.is_empty() {
            None
        } else {
            Some(ServerUser {
                external_id: payload.username.clone(),
                username: payload.username,
                is_admin: true,
            })
        };

        Ok(AuthResult {
            access_token: token_json,
            user,
            server_info: ServerInfo {
                external_id: format!("smb-{}-{}", target.host, target.share),
                name: format!("SMB {}/{}", target.host, target.share),
                version: "SMB2/3".into(),
                server_type: MediaServerType::Samba,
            },
        })
    }

    async fn get_server_info(&self, conn: &ServerConnection) -> AppResult<ServerInfo> {
        let target = validate_smb_url(&conn.server.base_url)?;
        let creds = Self::parse_creds(&conn.access_token);
        let _ = self.list_dir(&conn.server.base_url, &creds, "").await?;
        Ok(ServerInfo {
            external_id: format!("smb-{}-{}", target.host, target.share),
            name: conn.server.name.clone(),
            version: "SMB2/3".into(),
            server_type: MediaServerType::Samba,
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
        let entries = self.list_dir(&conn.server.base_url, &creds, "").await?;

        let mut libs = vec![Library {
            server_id: conn.server.id,
            server_type: MediaServerType::Samba,
            external_id: "root".into(),
            name: conn.server.name.clone(),
            collection_type: "samba".into(),
            item_count: Some(entries.len() as u64),
            has_image: false,
        }];

        for ent in entries.into_iter().filter(|e| e.is_dir) {
            libs.push(Library {
                server_id: conn.server.id,
                server_type: MediaServerType::Samba,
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
                .list_dir(&conn.server.base_url, &creds, &base_dir)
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
                "cannot inspect SMB root as media item".into(),
            ));
        }
        let creds = Self::parse_creds(&conn.access_token);
        let parent_dir = parent_rel_path(&rel_path);
        let entries = self
            .list_dir(&conn.server.base_url, &creds, &parent_dir)
            .await?;
        let target = entries
            .iter()
            .find(|e| e.rel_path == rel_path)
            .ok_or_else(|| AppError::NotFound(format!("Samba item '{rel_path}' not found")))?;
        let subs = collect_sibling_subtitles(target, &entries);
        Ok(Self::entry_to_media_item(conn.server.id, target, subs))
    }

    fn resolve_direct_stream(
        &self,
        _conn: &ServerConnection,
        external_item_id: &str,
        _source: &MediaSource,
    ) -> AppResult<ResolvedUpstreamStream> {
        let rel_path = Self::decode_id(external_item_id)?;
        // 返回内部标识协议 smp-smb://，由主服务路由直接通过 SambaAdapter 流式读取
        Ok(ResolvedUpstreamStream {
            url: format!("smp-smb://{rel_path}"),
            headers: Vec::new(),
        })
    }

    fn resolve_subtitle_stream(
        &self,
        _conn: &ServerConnection,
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
        Ok(Some(ResolvedUpstreamStream {
            url: format!("smp-smb://{sub_rel}"),
            headers: Vec::new(),
        }))
    }

    fn resolve_image_url(
        &self,
        _conn: &ServerConnection,
        _external_item_id: &str,
        _kind: ImageKind,
    ) -> AppResult<ResolvedUpstreamStream> {
        Err(AppError::NotFound(
            "Samba does not provide poster images".into(),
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
        if new_title.contains('/')
            || new_title.contains('\\')
            || new_title.contains('"')
            || new_title.contains(';')
            || new_title.contains('\0')
            || new_title.contains('\r')
            || new_title.contains('\n')
            || new_title.contains("..")
        {
            return Err(AppError::BadRequest("invalid Samba filename".into()));
        }
        let target = validate_smb_url(&conn.server.base_url)?;
        let creds = Self::parse_creds(&conn.access_token);
        let rel_path = Self::decode_id(external_item_id)?;
        let parent = parent_rel_path(&rel_path);
        let new_rel = if parent.is_empty() {
            new_title.to_string()
        } else {
            format!("{parent}/{new_title}")
        };
        let old_full = Self::full_share_subpath(&target, &rel_path)?.replace('/', "\\");
        let new_full = Self::full_share_subpath(&target, &new_rel)?.replace('/', "\\");
        Self::run_smb_cmd(
            &target,
            &creds,
            &format!("rename \"{old_full}\" \"{new_full}\""),
        )
        .await?;
        self.invalidate_cache(&conn.server.base_url).await;

        let new_id = Self::encode_id(&new_rel);
        self.get_media_item(conn, &new_id).await
    }

    async fn delete_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<()> {
        let target = validate_smb_url(&conn.server.base_url)?;
        let creds = Self::parse_creds(&conn.access_token);
        let rel_path = Self::decode_id(external_item_id)?;
        if rel_path.is_empty() {
            return Err(AppError::BadRequest("cannot delete SMB share root".into()));
        }
        if rel_path.contains('*') || rel_path.contains('?') {
            return Err(AppError::SecurityViolation(
                "wildcard characters are forbidden in SMB delete path".into(),
            ));
        }
        let full_sub = Self::full_share_subpath(&target, &rel_path)?.replace('/', "\\");
        // 先尝试按文件删除，若目标是目录则执行 deltree
        if Self::run_smb_cmd(&target, &creds, &format!("del \"{full_sub}\""))
            .await
            .is_err()
        {
            Self::run_smb_cmd(&target, &creds, &format!("deltree \"{full_sub}\"")).await?;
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

fn sanitize_smb_rel_path(raw: &str) -> AppResult<String> {
    if raw.contains('\0')
        || raw.contains('"')
        || raw.contains(';')
        || raw.contains('\r')
        || raw.contains('\n')
    {
        return Err(AppError::SecurityViolation(
            "invalid characters in SMB path".into(),
        ));
    }
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let mut clean = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(AppError::SecurityViolation(
                "SMB path traversal blocked".into(),
            ));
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
    is_supported_video_filename(name)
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

fn collect_sibling_subtitles(target: &SmbEntry, siblings: &[SmbEntry]) -> Vec<SubtitleStream> {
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
            let matches_stem = sib.name.to_lowercase().starts_with(&stem);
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
    entry: &SmbEntry,
    subtitle_streams: Vec<SubtitleStream>,
) -> MediaSource {
    let container = entry
        .name
        .rsplit('.')
        .next()
        .unwrap_or("mp4")
        .to_ascii_lowercase();
    let hint = infer_codecs_from_filename(&entry.name, &container);
    MediaSource {
        external_id: ext_id.to_string(),
        name: Some(entry.name.clone()),
        container,
        size_bytes: Some(entry.size_bytes),
        bitrate_bps: None,
        duration_secs: None,
        supports_direct_play: true,
        streams: Vec::new(),
        video_streams: vec![VideoStream {
            index: 0,
            codec: hint.video_codec.into(),
            profile: hint.video_profile.map(str::to_string),
            width: 1920,
            height: 1080,
            frame_rate: None,
            bitrate_bps: None,
            bit_depth: hint.video_bit_depth,
            color_space: None,
            color_transfer: None,
            is_hdr: false,
            is_default: true,
        }],
        audio_streams: vec![AudioStream {
            index: 1,
            codec: hint.audio_codec.into(),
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

/// 从字符串末尾精确剥离 `count` 个空白分隔的字段，避免 `rfind("0")` 误匹配日期中的数字 0。
fn strip_trailing_whitespace_tokens(s: &str, count: usize) -> Option<&str> {
    let mut rest = s.trim_end();
    for _ in 0..count {
        if rest.is_empty() {
            return None;
        }
        // 剥离最后一个非空白 token
        let idx = rest.rfind(|c: char| c.is_whitespace()).unwrap_or(0);
        if idx == 0 && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        rest = rest[..idx].trim_end();
    }
    Some(rest)
}

/// 解析 `smbclient` 的 `ls` 标准输出行：
/// 例如：`  My Movie (2025).mkv      A  12345678  Mon Oct  6 15:19:53 2025`
/// 支持含空格与中文字符的文件名、目录属性（D）、文件字节数与修改时间戳。
pub fn parse_smb_ls_output(stdout: &str, parent_rel: &str) -> Vec<SmbEntry> {
    let mut entries = Vec::new();
    for line in stdout.lines() {
        if !line.starts_with("  ") {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.ends_with("blocks available") {
            continue;
        }

        // 从右侧拆出 5 段 ctime 日期（Dow Mon DD HH:MM:SS YYYY）+ 1 段大小 + 1 段属性
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if tokens.len() < 8 {
            continue;
        }
        let n = tokens.len();
        let date_str = tokens[n - 5..n].join(" ");
        let Ok(size_bytes) = tokens[n - 6].parse::<u64>() else {
            continue;
        };
        let attrs = tokens[n - 7];
        if !attrs
            .chars()
            .all(|c| matches!(c, 'D' | 'A' | 'H' | 'S' | 'R' | 'N'))
        {
            continue;
        }

        let Some(raw_name) = strip_trailing_whitespace_tokens(line, 7) else {
            continue;
        };
        let name = raw_name.trim().to_string();
        if name.is_empty() || name == "." || name == ".." || name.starts_with('.') {
            continue;
        }

        let is_dir = attrs.contains('D');
        let rel_path = if parent_rel.is_empty() {
            name.clone()
        } else {
            format!("{parent_rel}/{name}")
        };
        let modified_at = NaiveDateTime::parse_from_str(&date_str, "%a %b %e %H:%M:%S %Y")
            .ok()
            .map(|ndt| ndt.and_utc());

        entries.push(SmbEntry {
            name,
            rel_path,
            is_dir,
            size_bytes,
            modified_at,
        });
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_smb_ls_handles_spaces_cjk_folders_and_dates() {
        let sample = "\
  .                                   D        0  Mon Oct  6 15:19:53 2025
  ..                                  D        0  Mon Oct  6 15:19:53 2025
  科幻合集 Sci-Fi                     D        0  Sun Oct  5 10:00:00 2025
  流浪地球 2 (2023).mkv               A 4294967296  Wed Feb  5 12:30:45 2025
  My Clip.mp4                         N  1048576  Mon Jan  1 08:00:00 2024

\t\t976761560 blocks of size 1024. 98541232 blocks available
";
        let entries = parse_smb_ls_output(sample, "Movies");
        assert_eq!(entries.len(), 3);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "科幻合集 Sci-Fi");
        assert_eq!(entries[0].rel_path, "Movies/科幻合集 Sci-Fi");

        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].name, "流浪地球 2 (2023).mkv");
        assert_eq!(entries[1].size_bytes, 4294967296);
        assert!(entries[1].modified_at.is_some());

        assert_eq!(entries[2].name, "My Clip.mp4");
        assert_eq!(entries[2].size_bytes, 1048576);
    }

    #[test]
    fn parse_smb_ls_handles_zero_size_folder_with_d_and_zero_in_timestamp() {
        let sample = concat!(
            "  Bajirao Mastani (2015) 4K UHD HEVC x265 DTS-HDMA 7.1 MSubs -DDR 8th Years      D        0  Sun Oct  5 10:00:00 2025\n",
            "  [FLsnow][Fate_Zero][1080p]          D        0  Mon Dec 06 10:00:00 2025\n",
        );
        let entries = parse_smb_ls_output(sample, "");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(
            entries[0].name,
            "Bajirao Mastani (2015) 4K UHD HEVC x265 DTS-HDMA 7.1 MSubs -DDR 8th Years"
        );
        assert_eq!(entries[0].size_bytes, 0);
        assert!(entries[1].is_dir);
        assert_eq!(entries[1].name, "[FLsnow][Fate_Zero][1080p]");
    }

    #[test]
    fn encode_decode_smb_id_blocks_traversal() {
        let id = SambaAdapter::encode_id("Movies/2025/test.mp4");
        assert_eq!(
            SambaAdapter::decode_id(&id).unwrap(),
            "Movies/2025/test.mp4"
        );
        let bad = B64_URL.encode(b"../etc/passwd");
        assert!(SambaAdapter::decode_id(&bad).is_err());
        // CQR-001: 必须阻断 smbclient -c 分号命令注入
        let cmd_inj = B64_URL.encode(b"x;!id");
        assert!(SambaAdapter::decode_id(&cmd_inj).is_err());
        assert!(sanitize_smb_rel_path("dir; !sh").is_err());
    }
}
