//! 统一媒体服务器适配器抽象契约（MediaServerAdapter）及防 SSRF 重定向的 HTTP 客户端构造器。

use async_trait::async_trait;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use smp_core::{
    AdapterCapabilities, AppError, AppResult, Library, MediaItem, MediaItemType, MediaSortBy,
    MediaSource, ServerConnection, ServerInfo, ServerUser, SortOrder, UpdateMediaItemMetadata,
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

/// 从无服务端元数据的文件型媒体源（Samba / WebDAV）的文件名与扩展名推断音视频编码提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InferredCodecHint {
    pub video_codec: &'static str,
    pub video_profile: Option<&'static str>,
    pub video_bit_depth: Option<u8>,
    pub audio_codec: &'static str,
}

/// 判断文件扩展名（不含点、大小写无关）是否为受支持的视频容器格式。
pub fn is_supported_video_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4"
            | "mkv"
            | "webm"
            | "mov"
            | "avi"
            | "m4v"
            | "ts"
            | "m2ts"
            | "mts"
            | "flv"
            | "f4v"
            | "wmv"
            | "asf"
            | "rm"
            | "rmvb"
            | "mpg"
            | "mpeg"
            | "vob"
            | "ogv"
            | "3gp"
            | "divx"
    )
}

/// 判断文件名扩展名是否为受支持的视频格式。
pub fn is_supported_video_filename(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, ext)| is_supported_video_extension(ext))
        .unwrap_or(false)
}

/// 根据容器扩展名与文件名常见编码标识（HEVC/x265/Ma10p/Hi10p/AV1/Xvid/AC3/DTS/FLAC）
/// 为 Samba / WebDAV 推断更准确的音视频编码，避免对 AVI/RMVB/WMV 或 Opus/FLAC MKV 做出错误的直播/拷贝决策。
pub fn infer_codecs_from_filename(filename: &str, container: &str) -> InferredCodecHint {
    let cont = container.trim().to_ascii_lowercase();
    let lower = filename.to_ascii_lowercase();

    // 老旧封装容器统一标为 unknown，由服务端混合 VAAPI 直接转码为规范 H.264/AAC HLS
    if matches!(
        cont.as_str(),
        "avi"
            | "wmv"
            | "asf"
            | "rm"
            | "rmvb"
            | "mpg"
            | "mpeg"
            | "vob"
            | "ogv"
            | "ogg"
            | "3gp"
            | "divx"
    ) {
        return InferredCodecHint {
            video_codec: "unknown",
            video_profile: None,
            video_bit_depth: None,
            audio_codec: "unknown",
        };
    }

    if cont == "webm" {
        let vcodec = if lower.contains("av1") || lower.contains("av01") {
            "av1"
        } else if lower.contains("vp8") {
            "vp8"
        } else {
            "vp9"
        };
        return InferredCodecHint {
            video_codec: vcodec,
            video_profile: None,
            video_bit_depth: Some(8),
            audio_codec: "opus",
        };
    }

    let mentions_hevc = lower.contains("hevc")
        || lower.contains("h265")
        || lower.contains("h.265")
        || lower.contains("x265")
        || lower.contains("ma10p");
    let mentions_h264_hi10 = lower.contains("hi10p")
        || lower.contains("hi10")
        || ((lower.contains("10bit") || lower.contains("10-bit"))
            && (lower.contains("x264") || lower.contains("h264") || lower.contains("avc")));
    let mentions_av1 = lower.contains("av1") || lower.contains("av01");
    let mentions_vp9 = lower.contains("vp9");
    let mentions_legacy_v = lower.contains("xvid") || lower.contains("divx");

    let (video_codec, video_profile, video_bit_depth) = if mentions_h264_hi10 {
        ("h264", Some("High 10"), Some(10))
    } else if mentions_hevc {
        let is_10 = lower.contains("10bit") || lower.contains("10-bit") || lower.contains("ma10p");
        (
            "hevc",
            if is_10 { Some("Main 10") } else { Some("Main") },
            Some(if is_10 { 10 } else { 8 }),
        )
    } else if mentions_av1 {
        ("av1", None, Some(8))
    } else if mentions_vp9 {
        ("vp9", None, Some(8))
    } else if mentions_legacy_v {
        ("mpeg4", None, Some(8))
    } else {
        ("h264", None, Some(8))
    };

    // 非 MP4/MOV 容器（MKV/TS/M2TS/FLV）的音频统一标为 unknown，确保 Remux 时转为浏览器通用的 AAC
    let audio_codec = if matches!(cont.as_str(), "mp4" | "m4v" | "mov") {
        if lower.contains("ac3")
            || lower.contains("eac3")
            || lower.contains("dts")
            || lower.contains("truehd")
            || lower.contains("flac")
        {
            "unknown"
        } else {
            "aac"
        }
    } else {
        "unknown"
    };

    InferredCodecHint {
        video_codec,
        video_profile,
        video_bit_depth,
        audio_codec,
    }
}

/// 将上游媒体服务器的 reqwest 网络/超时错误转换为友好、脱敏的应用错误，
/// 避免将包含长查询参数或内部细节的原始 reqwest 错误文本直接暴露给前端（AGENTS.md §16）。
pub fn format_upstream_http_error(
    server_label: &str,
    action: &str,
    err: &reqwest::Error,
) -> AppError {
    if err.is_timeout() {
        AppError::Upstream(format!(
            "{server_label} 响应超时（当前媒体库条目较多或正在后台扫库，请稍后重试，或切换为按名称排序/文件夹模式）"
        ))
    } else if err.is_connect() {
        AppError::Upstream(format!(
            "无法连接到 {server_label}（请确认服务器已开机在线且局域网地址可达）"
        ))
    } else {
        AppError::Upstream(format!("{server_label} {action}失败，请稍后重试"))
    }
}

/// 校验上游媒体服务器路径段 ID（Emby/Jellyfin/Plex item_id / library_id / parent_id），
/// 防止未校验的路径段携带 `..`、`/`、`?`、`#` 穿越访问上游特权接口（CQR-012）。
pub fn validate_upstream_segment_id(raw: &str) -> AppResult<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains("..")
        || trimmed.chars().any(|c| c.is_control())
    {
        return Err(AppError::BadRequest(
            "invalid upstream media identifier".into(),
        ));
    }
    Ok(trimmed)
}

fn allow_loopback_upstream_runtime() -> bool {
    if cfg!(test) {
        return true;
    }
    std::env::var("SMP_ALLOW_LOOPBACK_UPSTREAM")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

/// 校验并过滤 DNS 解析地址列表（GFR-011 / ADR-0006 §3 / CQR-004）：
/// - 对云元数据/未指定地址严格 **fail-all**；
/// - 生产模式（`!allow_loopback`）同样严格阻断解析出的回环地址（`127.0.0.0/8`、`::1`、`::ffff:127.0.0.1`），防 DNS 重定向回环自 SSRF；
/// - 兼容家庭双栈/mDNS 局域网 NAS：自动过滤伴随返回的 IPv6 链路本地地址（`fe80::/10`），仅当过滤后无任何可用地址时拒绝。
pub fn filter_resolved_addrs_with_policy(
    addrs: Vec<std::net::SocketAddr>,
    allow_loopback: bool,
) -> std::io::Result<Vec<std::net::SocketAddr>> {
    if addrs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolution returned no addresses",
        ));
    }
    if addrs
        .iter()
        .any(|a| smp_core::is_cloud_metadata_or_unspecified_ip(a.ip()))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolved to blocked cloud metadata or unspecified IP",
        ));
    }
    if !allow_loopback && addrs.iter().any(|a| smp_core::is_loopback_ip(a.ip())) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolved to loopback IP blocked in production mode",
        ));
    }
    let filtered: Vec<std::net::SocketAddr> = addrs
        .into_iter()
        .filter(|a| !smp_core::is_ipv6_link_local(a.ip()))
        .collect();
    if filtered.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "DNS resolved exclusively to blocked link-local IPv6 addresses",
        ));
    }
    Ok(filtered)
}

pub fn filter_resolved_addrs(
    addrs: Vec<std::net::SocketAddr>,
) -> std::io::Result<Vec<std::net::SocketAddr>> {
    filter_resolved_addrs_with_policy(addrs, allow_loopback_upstream_runtime())
}

/// 自定义防 DNS 重绑定解析器（`reqwest::dns::Resolve`，GFR-011 / CQR-004）：
/// 将解析、安全校验与本次建连绑定在同一次解析结果上，避免 TOCTOU 重绑定与生产回环绕过攻击。
#[derive(Debug, Default)]
pub struct SafeDnsResolver;

impl reqwest::dns::Resolve for SafeDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        let allow_loopback = allow_loopback_upstream_runtime();
        Box::pin(async move {
            let clean = host
                .trim_end_matches('.')
                .trim_matches(|c| c == '[' || c == ']')
                .to_ascii_lowercase();
            if clean == "metadata"
                || clean == "metadata.google.internal"
                || clean == "smart-media-transcoder"
                || clean == "smart-media-player"
                || (!allow_loopback && (clean == "localhost" || clean.ends_with(".localhost")))
            {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "blocked internal, loopback, or cloud metadata hostname",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            if let Ok(ip) = clean.parse::<std::net::IpAddr>() {
                let checked = filter_resolved_addrs_with_policy(
                    vec![std::net::SocketAddr::new(ip, 0)],
                    allow_loopback,
                )
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
                let addrs: reqwest::dns::Addrs = Box::new(checked.into_iter());
                return Ok(addrs);
            }
            let resolved: Vec<std::net::SocketAddr> = tokio::net::lookup_host((clean.as_str(), 0))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            let checked = filter_resolved_addrs_with_policy(resolved, allow_loopback)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
            let addrs: reqwest::dns::Addrs = Box::new(checked.into_iter());
            Ok(addrs)
        })
    }
}

/// 构造带 SSRF 跳转校验与 `SafeDnsResolver` 防 DNS 重绑定的 reqwest 客户端。
pub fn build_safe_http_client(timeout_secs: u64) -> AppResult<reqwest::Client> {
    let policy = Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.error("too many redirects");
        }
        let target = attempt.url().as_str();
        let allow_loopback = allow_loopback_upstream_runtime();
        let blocked = ["smart-media-transcoder", "smart-media-player"];
        if smp_core::validate_upstream_server_url(target, allow_loopback, &blocked).is_err() {
            return attempt.error("redirect target blocked by SSRF policy");
        }
        attempt.follow()
    });

    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(10))
        .dns_resolver(std::sync::Arc::new(SafeDnsResolver))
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

    #[test]
    fn filename_codec_inference_handles_legacy_and_anime_mkv() {
        assert!(is_supported_video_filename("classic.rmvb"));
        assert!(is_supported_video_filename("old_show.avi"));
        assert!(is_supported_video_filename("clip.wmv"));
        assert!(is_supported_video_filename("dvd.vob"));
        assert!(!is_supported_video_filename("notes.txt"));

        let avi = infer_codecs_from_filename("东京印象2009.avi", "avi");
        assert_eq!(avi.video_codec, "unknown");
        assert_eq!(avi.audio_codec, "unknown");

        let rmvb = infer_codecs_from_filename("movie.rmvb", "rmvb");
        assert_eq!(rmvb.video_codec, "unknown");

        let mkv_hevc = infer_codecs_from_filename("[VCB][Ma10p_1080p][x265_flac].mkv", "mkv");
        assert_eq!(mkv_hevc.video_codec, "hevc");
        assert_eq!(mkv_hevc.video_bit_depth, Some(10));
        assert_eq!(mkv_hevc.audio_codec, "unknown");

        let mkv_hi10 = infer_codecs_from_filename("Anime.[Hi10p][x264_opus].mkv", "mkv");
        assert_eq!(mkv_hi10.video_codec, "h264");
        assert_eq!(mkv_hi10.video_bit_depth, Some(10));
        assert_eq!(mkv_hi10.audio_codec, "unknown");

        let mp4 = infer_codecs_from_filename("Normal.Movie.2025.mp4", "mp4");
        assert_eq!(mp4.video_codec, "h264");
        assert_eq!(mp4.audio_codec, "aac");
    }

    #[test]
    fn filter_resolved_addrs_handles_dual_stack_and_blocks_metadata() {
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

        let lan = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 9, 100)), 0);
        let fe80 = SocketAddr::new(IpAddr::V6(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1)), 0);
        let imds = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 0);

        // 双栈局域网 NAS 返回 192.168.x.x + fe80:: 时过滤 fe80:: 保留合法局域网 IP
        let kept = filter_resolved_addrs(vec![fe80, lan]).unwrap();
        assert_eq!(kept, vec![lan]);

        // 混入云元数据 IP 时必须整组 fail-all 拒绝
        assert!(filter_resolved_addrs(vec![lan, imds]).is_err());

        // 仅有链路本地地址或空结果时拒绝
        assert!(filter_resolved_addrs(vec![fe80]).is_err());
        assert!(filter_resolved_addrs(vec![]).is_err());

        // CQR-004: 生产模式（allow_loopback = false）必须拦截 DNS 解析出的回环地址
        let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
        assert!(filter_resolved_addrs_with_policy(vec![loopback], false).is_err());
        assert!(filter_resolved_addrs_with_policy(vec![loopback], true).is_ok());

        // CQR-012: 上游路径段 ID 校验
        assert_eq!(validate_upstream_segment_id("abc123").unwrap(), "abc123");
        assert!(validate_upstream_segment_id("../Users/1").is_err());
        assert!(validate_upstream_segment_id("id?admin=1").is_err());
    }
}
