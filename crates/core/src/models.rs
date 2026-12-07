//! 厂商无关的核心领域模型定义（媒体服务器、媒体库、音视频流、播放决策、转码任务与硬件能力）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 支持对接的媒体服务器类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaServerType {
    Emby,
    Plex,
    Jellyfin,
    WebDav,
    Samba,
}

impl MediaServerType {
    pub fn as_str(&self) -> &'static str {
        match self {
            MediaServerType::Emby => "emby",
            MediaServerType::Plex => "plex",
            MediaServerType::Jellyfin => "jellyfin",
            MediaServerType::WebDav => "webdav",
            MediaServerType::Samba => "samba",
        }
    }
}

/// 媒体库排序字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaSortBy {
    Title,
    DateAdded,
    DateModified,
    ReleaseDate,
    Rating,
    Runtime,
}

/// 排序方向（正序 / 倒序）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortOrder {
    Asc,
    Desc,
}

/// 媒体服务器元信息（不包含任何明文密码或访问令牌）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaServer {
    pub id: Uuid,
    pub name: String,
    pub server_type: MediaServerType,
    pub base_url: String,
    pub external_server_id: Option<String>,
    pub server_version: Option<String>,
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct ServerConnection {
    pub server: MediaServer,
    pub access_token: String,
    pub client_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    pub external_id: String,
    pub name: String,
    pub version: String,
    pub server_type: MediaServerType,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerUser {
    pub external_id: String,
    pub username: String,
    pub is_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterCapabilities {
    pub supports_username_password_auth: bool,
    pub supports_api_key_auth: bool,
    pub supports_pin_auth: bool,
    pub supports_progress_reporting: bool,
    pub supports_direct_stream: bool,
    pub supports_external_subtitles: bool,
    pub supports_folder_browsing: bool,
    pub supports_item_edit: bool,
    pub supports_item_delete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Library {
    pub server_id: Uuid,
    pub server_type: MediaServerType,
    pub external_id: String,
    pub name: String,
    pub collection_type: String,
    pub item_count: Option<u64>,
    pub has_image: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaItemType {
    Folder,
    Movie,
    Series,
    Season,
    Episode,
    Video,
    Other,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateMediaItemMetadata {
    pub title: Option<String>,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub genres: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaItem {
    pub server_id: Uuid,
    pub server_type: MediaServerType,
    pub external_id: String,
    pub title: String,
    pub original_title: Option<String>,
    pub item_type: MediaItemType,
    pub overview: Option<String>,
    pub year: Option<i32>,
    pub rating: Option<f32>,
    pub runtime_secs: Option<f64>,
    pub resume_position_secs: Option<f64>,
    pub watched: bool,
    pub series_name: Option<String>,
    pub series_id: Option<String>,
    pub season_number: Option<i32>,
    pub episode_number: Option<i32>,
    pub genres: Vec<String>,
    pub has_poster: bool,
    pub has_backdrop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_added: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_modified: Option<DateTime<Utc>>,
    pub media_sources: Vec<MediaSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaSource {
    pub external_id: String,
    pub name: Option<String>,
    pub container: String,
    pub size_bytes: Option<u64>,
    pub bitrate_bps: Option<u64>,
    pub duration_secs: Option<f64>,
    pub supports_direct_play: bool,
    pub streams: Vec<MediaStream>,
    pub video_streams: Vec<VideoStream>,
    pub audio_streams: Vec<AudioStream>,
    pub subtitle_streams: Vec<SubtitleStream>,
    #[serde(skip_serializing)]
    pub direct_stream_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamKind {
    Video,
    Audio,
    Subtitle,
    Attachment,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaStream {
    pub index: i32,
    pub kind: StreamKind,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VideoStream {
    pub index: i32,
    pub codec: String,
    pub profile: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f32>,
    pub bitrate_bps: Option<u64>,
    pub bit_depth: Option<u8>,
    pub color_space: Option<String>,
    pub color_transfer: Option<String>,
    pub is_hdr: bool,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioStream {
    pub index: i32,
    pub codec: String,
    pub channels: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bitrate_bps: Option<u64>,
    pub language: Option<String>,
    pub title: Option<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleStream {
    pub index: i32,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_external: bool,
    pub is_text_based: bool,
    #[serde(skip_serializing)]
    pub external_path: Option<String>,
}

impl SubtitleStream {
    pub fn codec_is_text_based(codec: &str) -> bool {
        matches!(
            codec.to_ascii_lowercase().as_str(),
            "srt"
                | "subrip"
                | "vtt"
                | "webvtt"
                | "ass"
                | "ssa"
                | "mov_text"
                | "tx3g"
                | "smi"
                | "sami"
                | "ttml"
                | "dfxp"
                | "text"
        )
    }

    pub fn codec_is_image_based(codec: &str) -> bool {
        matches!(
            codec.to_ascii_lowercase().as_str(),
            "pgs"
                | "pgssub"
                | "hdmv_pgs_subtitle"
                | "vobsub"
                | "dvdsub"
                | "dvd_subtitle"
                | "dvbsub"
                | "dvb_subtitle"
                | "xsub"
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ClientCodecSupport {
    pub codec: String,
    pub supported: bool,
    pub smooth: bool,
    pub power_efficient: bool,
}

/// 浏览器端探测并上报的容器、音视频编解码与硬件解码能力摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackCapabilities {
    pub containers: Vec<String>,
    pub video_codecs: Vec<ClientCodecSupport>,
    pub audio_codecs: Vec<String>,
    pub supports_mse: bool,
    pub supports_hls_native: bool,
    pub supports_hdr: bool,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub user_agent_family: Option<String>,
}

impl Default for PlaybackCapabilities {
    fn default() -> Self {
        Self {
            containers: vec!["mp4".into(), "webm".into()],
            video_codecs: vec![
                ClientCodecSupport {
                    codec: "h264".into(),
                    supported: true,
                    smooth: true,
                    power_efficient: true,
                },
                ClientCodecSupport {
                    codec: "vp9".into(),
                    supported: true,
                    smooth: true,
                    power_efficient: false,
                },
            ],
            audio_codecs: vec!["aac".into(), "mp3".into(), "opus".into(), "flac".into()],
            supports_mse: true,
            supports_hls_native: false,
            supports_hdr: false,
            max_width: Some(3840),
            max_height: Some(2160),
            user_agent_family: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackMethod {
    DirectPlay,
    Remux,
    Transcode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleMode {
    None,
    SidecarVtt,
    BurnIn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccelerationMethod {
    None,
    Vaapi,
    Qsv,
    Nvenc,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionReason {
    ClientCompatibleDirectPlay,
    ContainerRequiresRemux,
    AudioCodecRequiresRemux,
    ContainerAndAudioRequireRemux,
    LegacyContainerRequiresTranscode,
    VideoCodecUnsupported,
    ResolutionExceedsLimit,
    BitrateExceedsLimit,
    HdrRequiresToneMappingOrTranscode,
    ImageSubtitleRequiresBurnIn,
    UserForcedTranscode,
    UserForcedRemux,
    SourceDoesNotSupportDirectPlay,
}

/// 播放决策引擎输出的最终策略（含可读解释与机器可读原因码）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackDecision {
    pub method: PlaybackMethod,
    pub target_container: String,
    pub target_video_codec: Option<String>,
    pub target_audio_codec: Option<String>,
    pub target_max_height: Option<u32>,
    pub target_video_bitrate_kbps: Option<u32>,
    pub subtitle_mode: SubtitleMode,
    pub selected_audio_stream_index: Option<i32>,
    pub selected_subtitle_stream_index: Option<i32>,
    pub acceleration: AccelerationMethod,
    pub reason: DecisionReason,
    pub explanation: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamDeliveryType {
    Native,
    Hls,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtitleTrackInfo {
    pub stream_index: i32,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: String,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_text_based: bool,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybackSession {
    pub session_id: Uuid,
    pub server_id: Uuid,
    pub server_type: MediaServerType,
    pub external_item_id: String,
    pub media_source_id: String,
    pub decision: PlaybackDecision,
    pub stream_type: StreamDeliveryType,
    pub playback_url: String,
    pub transcode_job_id: Option<Uuid>,
    pub subtitles: Vec<SubtitleTrackInfo>,
    pub audio_tracks: Vec<AudioStream>,
    pub duration_secs: Option<f64>,
    pub start_position_secs: f64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranscodeStatus {
    Queued,
    Preparing,
    Running,
    Completed,
    Failed,
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodeTargetConfig {
    pub mode: PlaybackMethod,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub max_height: Option<u32>,
    pub video_bitrate_kbps: Option<u32>,
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub burn_in_subtitle: bool,
    pub start_time_secs: f64,
    pub preferred_acceleration: AccelerationMethod,
    pub allow_software_fallback: bool,
}

/// 单个 FFmpeg 转码 / 封装任务的可观测状态记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscodeJob {
    pub job_id: Uuid,
    pub session_id: Uuid,
    pub source_ref: String,
    pub target: TranscodeTargetConfig,
    pub status: TranscodeStatus,
    pub active_acceleration: AccelerationMethod,
    pub fallback_used: bool,
    pub progress_percent: Option<f32>,
    pub pid: Option<u32>,
    pub exit_code: Option<i32>,
    pub error_details: Option<String>,
    pub output_dir: String,
    pub started_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareDevice {
    pub kind: AccelerationMethod,
    pub device_path: Option<String>,
    pub vendor: String,
    pub name: String,
    pub available: bool,
    pub verified: bool,
    pub supported_encoders: Vec<String>,
    pub supported_decoders: Vec<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareReport {
    pub ffmpeg_version: Option<String>,
    pub ffmpeg_license_note: String,
    pub hwaccels: Vec<String>,
    pub devices: Vec<HardwareDevice>,
    pub recommended_acceleration: AccelerationMethod,
    pub probed_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub prefer_direct_play: bool,
    pub prefer_hardware_accel: bool,
    pub allow_software_fallback: bool,
    pub max_transcode_height: u32,
    pub max_video_bitrate_kbps: u32,
    pub default_subtitle_language: String,
    pub default_audio_language: String,
    pub subtitle_font_size: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            prefer_direct_play: true,
            prefer_hardware_accel: true,
            allow_software_fallback: true,
            max_transcode_height: 1080,
            max_video_bitrate_kbps: 12000,
            default_subtitle_language: "chi".to_string(),
            default_audio_language: "und".to_string(),
            subtitle_font_size: 22,
        }
    }
}
