//! 应用全局运行态（AppState）：汇总 SQLite 存储层、五大媒体源适配器（Emby / Jellyfin / Plex / WebDAV / Samba）、
//! 转码客户端、条目详情与硬件报告内存 TTL 缓存、活跃播放会话及受限沙箱文件管理器。

use smp_adapters::{build_safe_http_client, MediaServerAdapter};
use smp_core::{
    AppResult, HardwareReport, MediaItem, MediaServerType, MediaSource, PlaybackSession,
};
use smp_emby::EmbyAdapter;
use smp_jellyfin::JellyfinAdapter;
use smp_plex::PlexAdapter;
use smp_samba::SambaAdapter;
use smp_storage::Storage;
use smp_webdav::WebDavAdapter;
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::fframes_ext::FframesExtension;
use crate::file_manager::FileManager;
use crate::transcoder_client::TranscoderClient;

#[derive(Clone)]
pub struct ActivePlaybackSession {
    pub session: PlaybackSession,
    pub item_title: String,
    pub source: MediaSource,
    pub upstream_stream_url: String,
    pub upstream_headers: Vec<(String, String)>,
    /// 单会话随机内网桥接令牌（仅用于 FFmpeg 读取 `/internal/sessions/{id}/raw`，避免上游凭据进入 FFmpeg argv）
    pub bridge_token: String,
    pub last_accessed: Instant,
}

/// 后端短时托管的 Plex PIN 授权记录（GFR-012 / ADR-0006 §5）。
/// 绝不向浏览器下发 `auth_token`，并通过 `(pin_id, client_id)` 双向绑定防令牌劫持。
#[derive(Clone, Debug)]
pub struct PendingPlexPin {
    pub pin_id: u64,
    pub code: String,
    pub auth_url: String,
    pub client_id: String,
    pub auth_token: Option<String>,
    pub created_at: Instant,
    pub attempts: u8,
}

const MAX_RATE_LIMIT_BUCKETS: usize = 1024;

/// 按客户端 IP 独立隔离的滑动窗口限流器（GFR-005 / ADR-0006 §2）：
/// - 上限 1,024 桶，满桶时先清理过期空桶，仍超限时淘汰最近访问最旧的桶（LRU）；
/// - 触发限流时返回剩余等待秒数，供响应层设置 `Retry-After` 头。
#[derive(Clone)]
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Arc<Mutex<HashMap<IpAddr, VecDeque<Instant>>>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn check(&self, ip: IpAddr) -> Result<(), u64> {
        let mut guard = self.buckets.lock().await;
        let now = Instant::now();

        if !guard.contains_key(&ip) && guard.len() >= MAX_RATE_LIMIT_BUCKETS {
            // 先清理全部过期记录并回收空桶
            for q in guard.values_mut() {
                while let Some(&front) = q.front() {
                    if now.duration_since(front) >= self.window {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
            }
            guard.retain(|_, q| !q.is_empty());

            // 若活跃桶数仍达上限，按最后访问时间淘汰最旧桶（LRU）
            if guard.len() >= MAX_RATE_LIMIT_BUCKETS {
                if let Some(oldest_ip) = guard
                    .iter()
                    .min_by_key(|(_, q)| q.back().copied().unwrap_or(now))
                    .map(|(k, _)| *k)
                {
                    guard.remove(&oldest_ip);
                }
            }
        }

        let bucket = guard.entry(ip).or_default();
        while let Some(&front) = bucket.front() {
            if now.duration_since(front) >= self.window {
                bucket.pop_front();
            } else {
                break;
            }
        }

        if bucket.len() >= self.max_requests {
            let remaining = bucket
                .front()
                .map(|&front| self.window.saturating_sub(now.duration_since(front)))
                .unwrap_or(Duration::from_secs(1));
            let retry_after = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
            return Err(retry_after.max(1));
        }

        bucket.push_back(now);
        Ok(())
    }
}

/// 从请求头与连接信息中安全提取客户端 IP（GFR-005）：
/// 仅当 `trust_proxy == true` 时采信代理头，且取 `X-Forwarded-For` **最右**有效 IP（防范客户端伪造首跳）。
pub fn extract_client_ip(
    headers: &axum::http::HeaderMap,
    connect_info: Option<SocketAddr>,
    trust_proxy: bool,
) -> IpAddr {
    if trust_proxy {
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            for raw_hop in xff.split(',').rev() {
                if let Some(ip) = parse_forwarded_ip(raw_hop) {
                    return ip;
                }
            }
        }
        if let Some(xri) = headers.get("x-real-ip").and_then(|v| v.to_str().ok()) {
            if let Some(ip) = parse_forwarded_ip(xri) {
                return ip;
            }
        }
    }
    connect_info
        .map(|addr| addr.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn parse_forwarded_ip(raw: &str) -> Option<IpAddr> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Ok(sa) = trimmed.parse::<SocketAddr>() {
        return Some(sa.ip());
    }
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Ok(ip) = inner.parse::<IpAddr>() {
            return Some(ip);
        }
    }
    None
}

type ItemDetailCache = Arc<RwLock<HashMap<(Uuid, String), (Instant, MediaItem)>>>;

#[derive(Clone)]
pub struct AppState {
    pub storage: Storage,
    pub emby: EmbyAdapter,
    pub jellyfin: JellyfinAdapter,
    pub plex: PlexAdapter,
    pub webdav: WebDavAdapter,
    pub samba: SambaAdapter,
    pub transcoder: TranscoderClient,
    pub stream_http: reqwest::Client,
    pub sessions: Arc<RwLock<HashMap<Uuid, ActivePlaybackSession>>>,
    /// 媒体详情短时内存缓存（120s），避免切画质/切音轨时重复向上游服务器请求详情
    pub item_detail_cache: ItemDetailCache,
    /// 硬件探测结果短时缓存（30s），避免每次切画质阻塞等待转码器 /hardware
    pub hardware_cache: Arc<RwLock<Option<(Instant, HardwareReport)>>>,
    pub auth_rate_limiter: RateLimiter,
    pub file_write_rate_limiter: RateLimiter,
    pub studio_render_rate_limiter: RateLimiter,
    /// Plex PIN 后端短时托管缓存（15 分钟 TTL，上限 64 条）
    pub pending_plex_pins: Arc<RwLock<HashMap<u64, PendingPlexPin>>>,
    /// 是否信任反代 X-Forwarded-For / X-Real-IP（默认 false）
    pub trust_proxy: bool,
    pub fframes: FframesExtension,
    pub file_manager: FileManager,
    pub internal_token: String,
    pub internal_base_url: String,
    /// 可选管理鉴权令牌（设置 `SMP_ADMIN_TOKEN` 时强制保护管理与写操作接口）
    pub admin_token: Option<String>,
    /// 显式允许的跨源白名单（`SMP_ALLOWED_ORIGINS`，逗号分隔）
    pub allowed_origins: Vec<String>,
    /// 共享转码缓存目录（用于向转码器传递文本硬烧录字幕文件）
    pub transcode_dir: std::path::PathBuf,
    /// 是否允许上游媒体服务器指向回环地址（生产默认 false，防止自 SSRF；测试或 `SMP_ALLOW_LOOPBACK_UPSTREAM=1` 时开启）
    pub allow_loopback_upstream: bool,
    /// 转码器主机名（用于阻止通过 `/servers` 配置指向内部转码服务的自 SSRF）
    pub transcoder_host: Option<String>,
    /// 本服务内网主机名（用于阻止指向自身的自 SSRF）
    pub self_host: Option<String>,
}

impl AppState {
    pub fn new(
        storage: Storage,
        transcoder: TranscoderClient,
        fframes: FframesExtension,
    ) -> AppResult<Self> {
        Self::with_file_manager(storage, transcoder, fframes, FileManager::from_env())
    }

    pub fn with_file_manager(
        storage: Storage,
        transcoder: TranscoderClient,
        fframes: FframesExtension,
        file_manager: FileManager,
    ) -> AppResult<Self> {
        Self::with_config(
            storage,
            transcoder,
            fframes,
            file_manager,
            "smp-dev-internal-token".to_string(),
        )
    }

    /// 生产入口构造器：显式接收由 `main.rs` 单点校验通过的 `internal_token`，避免双重解析环境变量（GFR-008）。
    pub fn with_config(
        storage: Storage,
        transcoder: TranscoderClient,
        fframes: FframesExtension,
        file_manager: FileManager,
        internal_token: String,
    ) -> AppResult<Self> {
        let internal_base_url = std::env::var("SMP_SELF_URL")
            .unwrap_or_else(|_| "http://smart-media-player:8080".to_string());
        let admin_token = std::env::var("SMP_ADMIN_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let allowed_origins: Vec<String> = std::env::var("SMP_ALLOWED_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let trust_proxy = std::env::var("SMP_TRUST_PROXY")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true"));
        let transcode_dir = std::path::PathBuf::from(
            std::env::var("SMP_TRANSCODE_DIR")
                .unwrap_or_else(|_| "/app/cache/transcode".to_string()),
        );
        let allow_loopback_upstream = std::env::var("SMP_ALLOW_LOOPBACK_UPSTREAM")
            .ok()
            .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true"));
        let transcoder_host = std::env::var("SMP_TRANSCODER_URL")
            .ok()
            .and_then(|u| url::Url::parse(&u).ok())
            .and_then(|u| u.host_str().map(str::to_string));
        let self_host = url::Url::parse(&internal_base_url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string));
        Ok(Self {
            storage,
            emby: EmbyAdapter::new()?,
            jellyfin: JellyfinAdapter::new()?,
            plex: PlexAdapter::new()?,
            webdav: WebDavAdapter::new()?,
            samba: SambaAdapter::new()?,
            transcoder,
            // Long timeout for proxied Direct Play video streams (supports multi-hour movies)
            stream_http: build_safe_http_client(3600)?,
            sessions: Arc::new(RwLock::new(HashMap::new())),
            item_detail_cache: Arc::new(RwLock::new(HashMap::new())),
            hardware_cache: Arc::new(RwLock::new(None)),
            auth_rate_limiter: RateLimiter::new(20, Duration::from_secs(60)),
            file_write_rate_limiter: RateLimiter::new(30, Duration::from_secs(60)),
            studio_render_rate_limiter: RateLimiter::new(6, Duration::from_secs(60)),
            pending_plex_pins: Arc::new(RwLock::new(HashMap::new())),
            trust_proxy,
            fframes,
            file_manager,
            internal_token,
            internal_base_url,
            admin_token,
            allowed_origins,
            transcode_dir,
            allow_loopback_upstream,
            transcoder_host,
            self_host,
        })
    }

    pub fn adapter_for(&self, server_type: MediaServerType) -> &dyn MediaServerAdapter {
        match server_type {
            MediaServerType::Emby => &self.emby,
            MediaServerType::Jellyfin => &self.jellyfin,
            MediaServerType::Plex => &self.plex,
            MediaServerType::WebDav => &self.webdav,
            MediaServerType::Samba => &self.samba,
        }
    }

    pub fn first_source(item: &MediaItem, media_source_id: Option<&str>) -> Option<MediaSource> {
        if let Some(id) = media_source_id {
            if let Some(found) = item.media_sources.iter().find(|s| s.external_id == id) {
                return Some(found.clone());
            }
        }
        item.media_sources.first().cloned()
    }

    /// 签发由 `SMP_ADMIN_TOKEN` 派生的 HMAC-SHA256 管理会话 Cookie 值（有效期 7 天，GFR-003）。
    pub fn issue_admin_session_cookie(&self) -> Option<String> {
        let admin_token = self.admin_token.as_deref()?;
        let exp = chrono::Utc::now().timestamp() + 7 * 86_400;
        let signing_key =
            smp_core::hmac_sha256_hex(admin_token.as_bytes(), b"smp-admin-session-key-v1");
        let sig = smp_core::hmac_sha256_hex(signing_key.as_bytes(), format!("{exp}").as_bytes());
        Some(format!("{exp}.{sig}"))
    }

    /// 校验请求 `Cookie` 头中的 `smp_admin_session` 是否有效且未过期（常量时间比较）。
    pub fn verify_admin_session_cookie(&self, cookie_header: &str) -> bool {
        let Some(admin_token) = self.admin_token.as_deref() else {
            return true;
        };
        let signing_key =
            smp_core::hmac_sha256_hex(admin_token.as_bytes(), b"smp-admin-session-key-v1");
        for part in cookie_header.split(';') {
            let trimmed = part.trim();
            if let Some(val) = trimmed.strip_prefix("smp_admin_session=") {
                if let Some((exp_str, sig)) = val.split_once('.') {
                    if let Ok(exp) = exp_str.parse::<i64>() {
                        if exp >= chrono::Utc::now().timestamp() {
                            let expected = smp_core::hmac_sha256_hex(
                                signing_key.as_bytes(),
                                exp_str.as_bytes(),
                            );
                            if smp_core::constant_time_eq(sig, &expected) {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }
}
