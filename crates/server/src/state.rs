//! 应用全局运行态（AppState）：汇总存储层、三方媒体服务器适配器、转码客户端、活跃会话与文件管理器。

use smp_adapters::{build_safe_http_client, MediaServerAdapter};
use smp_core::{AppResult, MediaItem, MediaServerType, MediaSource, PlaybackSession};
use smp_emby::EmbyAdapter;
use smp_jellyfin::JellyfinAdapter;
use smp_plex::PlexAdapter;
use smp_samba::SambaAdapter;
use smp_storage::Storage;
use smp_webdav::WebDavAdapter;
use std::collections::{HashMap, VecDeque};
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
}

/// 面向敏感接口（如服务器认证测试/创建）的滑动窗口限流器。
#[derive(Clone)]
pub struct RateLimiter {
    max_requests: usize,
    window: Duration,
    hits: Arc<Mutex<VecDeque<Instant>>>,
}

impl RateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            hits: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    pub async fn allow(&self) -> bool {
        let mut guard = self.hits.lock().await;
        let now = Instant::now();
        while let Some(&front) = guard.front() {
            if now.duration_since(front) > self.window {
                guard.pop_front();
            } else {
                break;
            }
        }
        if guard.len() >= self.max_requests {
            return false;
        }
        guard.push_back(now);
        true
    }
}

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
    pub auth_rate_limiter: RateLimiter,
    pub fframes: FframesExtension,
    pub file_manager: FileManager,
    pub internal_token: String,
    pub internal_base_url: String,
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
        let internal_token = std::env::var("SMP_INTERNAL_TOKEN")
            .unwrap_or_else(|_| "smp-dev-internal-token".to_string());
        let internal_base_url = std::env::var("SMP_SELF_URL")
            .unwrap_or_else(|_| "http://smart-media-player:8080".to_string());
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
            auth_rate_limiter: RateLimiter::new(20, Duration::from_secs(60)),
            fframes,
            file_manager,
            internal_token,
            internal_base_url,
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
}
