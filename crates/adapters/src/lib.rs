//! 统一媒体服务器适配器抽象契约（MediaServerAdapter）及防 SSRF 重定向的 HTTP 客户端构造器。

use async_trait::async_trait;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use smp_core::{
    validate_server_url, AdapterCapabilities, AppError, AppResult, Library, MediaItem,
    MediaItemType, MediaSortBy, MediaSource, ServerConnection, ServerInfo, ServerUser, SortOrder,
    UpdateMediaItemMetadata,
};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthCredentials {
    pub username: Option<String>,
    pub password: Option<String>,
    pub api_key: Option<String>,
    pub access_token: Option<String>,
    #[serde(default)]
    pub domain: Option<String>,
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
    #[serde(default)]
    pub sort_by: Option<MediaSortBy>,
    #[serde(default)]
    pub sort_order: Option<SortOrder>,
}

/// 将用户输入的搜索词按空白拆分为小写多关键词（支持中英文混合分词）。
pub fn split_search_tokens(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 挑选最具区分度的主关键词（非 ASCII 中文/日文字符权重 3 > 字母 2 > 数字 1），
/// 避免在多词查询（如 "1982 招新"）时优先用高频纯数字词查询上游接口导致结果被截断。
pub fn primary_search_term(tokens: &[String]) -> &str {
    fn specificity(s: &str) -> usize {
        s.chars()
            .map(|c| {
                if !c.is_ascii() {
                    3
                } else if c.is_ascii_alphabetic() {
                    2
                } else {
                    1
                }
            })
            .sum()
    }
    tokens
        .iter()
        .max_by_key(|t| (specificity(t), t.chars().count()))
        .map(|s| s.as_str())
        .unwrap_or("")
}

/// 判断给定的一组文本字段（标题、原名、剧集名、路径等）是否同时命中所有搜索关键词（AND 匹配，忽略大小写）。
pub fn matches_search_tokens(tokens: &[String], fields: &[Option<&str>]) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let lowered: Vec<String> = fields
        .iter()
        .filter_map(|f| f.map(|s| s.to_lowercase()))
        .collect();
    tokens
        .iter()
        .all(|tok| lowered.iter().any(|field| field.contains(tok)))
}

/// 判断单个 MediaItem 是否命中所有搜索关键词（综合标题、原名、剧集名与文件路径）。
pub fn media_item_matches_tokens(item: &MediaItem, tokens: &[String]) -> bool {
    matches_search_tokens(
        tokens,
        &[
            Some(item.title.as_str()),
            item.original_title.as_deref(),
            item.series_name.as_deref(),
            item.file_path.as_deref(),
        ],
    )
}

/// 对媒体列表执行统一排序（文件夹在 folder_mode 下优先排在前面，文件按指定字段与正/倒序排列）。
pub fn sort_media_items(
    items: &mut [MediaItem],
    sort_by: MediaSortBy,
    order: SortOrder,
    folders_first: bool,
) {
    items.sort_by(|a, b| {
        if folders_first {
            let a_dir = a.item_type == MediaItemType::Folder;
            let b_dir = b.item_type == MediaItemType::Folder;
            if a_dir != b_dir {
                return b_dir.cmp(&a_dir);
            }
        }
        let cmp = match sort_by {
            MediaSortBy::Title => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            MediaSortBy::DateAdded => a
                .date_added
                .or(a.date_modified)
                .cmp(&b.date_added.or(b.date_modified)),
            MediaSortBy::DateModified => a
                .date_modified
                .or(a.date_added)
                .cmp(&b.date_modified.or(b.date_added)),
            MediaSortBy::ReleaseDate => a
                .year
                .unwrap_or(0)
                .cmp(&b.year.unwrap_or(0))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
            MediaSortBy::Rating => a
                .rating
                .unwrap_or(-1.0)
                .total_cmp(&b.rating.unwrap_or(-1.0)),
            MediaSortBy::Runtime => a
                .runtime_secs
                .unwrap_or(0.0)
                .total_cmp(&b.runtime_secs.unwrap_or(0.0)),
        };
        match order {
            SortOrder::Asc => cmp,
            SortOrder::Desc => cmp.reverse(),
        }
    });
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
        .no_proxy()
        .user_agent("SmartMediaPlayer/0.1.0")
        .build()
        .map_err(|e| AppError::Internal(format!("failed to construct http client: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_keyword_search_matches_title_and_path() {
        let tokens = split_search_tokens("  1982   招新 ");
        assert_eq!(tokens, vec!["1982".to_string(), "招新".to_string()]);
        assert_eq!(primary_search_term(&tokens), "招新");
        assert!(matches_search_tokens(
            &tokens,
            &[
                Some("[2026-09-19][团队招新].mp4"),
                Some("/media/1982直播/clip.mp4")
            ]
        ));
        assert!(!matches_search_tokens(
            &tokens,
            &[Some("2026 团队招新.mp4"), None]
        ));
    }
}
