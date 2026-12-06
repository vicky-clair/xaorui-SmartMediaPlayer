//! 统一媒体服务器适配器抽象契约（MediaServerAdapter）及防 SSRF 重定向的 HTTP 客户端构造器。

use async_trait::async_trait;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use smp_core::{
    validate_server_url, AdapterCapabilities, AppError, AppResult, Library, MediaItem, MediaSource,
    ServerConnection, ServerInfo, ServerUser, UpdateMediaItemMetadata,
};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthCredentials {
    pub username: Option<String>,
    pub password: Option<String>,
    pub api_key: Option<String>,
    pub access_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AuthResult {
    pub access_token: String,
    pub user: Option<ServerUser>,
    pub server_info: ServerInfo,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaQuery {
    pub library_id: Option<String>,
    pub parent_id: Option<String>,
    pub search: Option<String>,
    pub start_index: u32,
    pub limit: u32,
    pub resume_only: bool,
    pub latest_only: bool,
    #[serde(default)]
    pub folder_mode: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaListPage {
    pub items: Vec<MediaItem>,
    pub total_count: u64,
}

#[derive(Debug, Clone)]
pub struct ResolvedUpstreamStream {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageKind {
    Poster,
    Backdrop,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackReport {
    pub session_id: String,
    pub external_item_id: String,
    pub media_source_id: String,
    pub position_secs: f64,
    pub duration_secs: Option<f64>,
    pub is_paused: bool,
    pub play_method: String,
}

/// Emby / Jellyfin / Plex 适配器的统一接口契约，各厂商实现保持严格隔离。
#[async_trait]
pub trait MediaServerAdapter: Send + Sync {
    fn capabilities(&self) -> AdapterCapabilities;

    async fn validate_connection(&self, base_url: &str) -> AppResult<ServerInfo>;

    async fn authenticate(
        &self,
        base_url: &str,
        client_id: &str,
        creds: &AuthCredentials,
    ) -> AppResult<AuthResult>;

    async fn get_server_info(&self, conn: &ServerConnection) -> AppResult<ServerInfo>;

    async fn get_current_user(&self, conn: &ServerConnection) -> AppResult<Option<ServerUser>>;

    async fn list_libraries(&self, conn: &ServerConnection) -> AppResult<Vec<Library>>;

    async fn list_media_items(
        &self,
        conn: &ServerConnection,
        query: &MediaQuery,
    ) -> AppResult<MediaListPage>;

    async fn get_media_item(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<MediaItem>;

    async fn get_media_sources(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
    ) -> AppResult<Vec<MediaSource>> {
        let item = self.get_media_item(conn, external_item_id).await?;
        Ok(item.media_sources)
    }

    fn resolve_direct_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        source: &MediaSource,
    ) -> AppResult<ResolvedUpstreamStream>;

    fn resolve_subtitle_stream(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        source: &MediaSource,
        stream_index: i32,
    ) -> AppResult<Option<ResolvedUpstreamStream>>;

    fn resolve_image_url(
        &self,
        conn: &ServerConnection,
        external_item_id: &str,
        kind: ImageKind,
    ) -> AppResult<ResolvedUpstreamStream>;

    async fn report_playback_started(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()>;

    async fn report_playback_progress(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()>;

    async fn report_playback_stopped(
        &self,
        conn: &ServerConnection,
        report: &PlaybackReport,
    ) -> AppResult<()>;

    async fn update_media_item(
        &self,
        _conn: &ServerConnection,
        _external_item_id: &str,
        _update: &UpdateMediaItemMetadata,
    ) -> AppResult<MediaItem> {
        Err(AppError::BadRequest(
            "this media server adapter does not support metadata editing".into(),
        ))
    }

    async fn delete_media_item(
        &self,
        _conn: &ServerConnection,
        _external_item_id: &str,
    ) -> AppResult<()> {
        Err(AppError::BadRequest(
            "this media server adapter does not support item deletion".into(),
        ))
    }

    async fn refresh_library(
        &self,
        _conn: &ServerConnection,
        _library_id: Option<&str>,
    ) -> AppResult<()> {
        Ok(())
    }
}

/// 构造带 SSRF 跳转校验的 reqwest 客户端，每一跳重定向均经过安全 URL 检查。
pub fn build_safe_http_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.error("too many redirects");
        }
        let target = attempt.url().as_str();
        if validate_server_url(target).is_err() {
            return attempt.error("redirect target blocked by SSRF policy");
        }
        attempt.follow()
    });

    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(10))
        .redirect(policy)
        .user_agent("SmartMediaPlayer/0.1.0")
        .build()
        .map_err(|e| AppError::Internal(format!("failed to construct http client: {e}")))
}
