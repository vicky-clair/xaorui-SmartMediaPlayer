/**
 * SmartMediaPlayer 前后端统一领域模型 TypeScript 类型定义。
 * 与后端 crates/core/src/models.rs 及 /api/v1/* 响应结构保持一致，不含任何厂商私有字段。
 */
export type MediaServerType = 'emby' | 'plex' | 'jellyfin' | 'webdav' | 'samba';

export type MediaSortBy =
  | 'title'
  | 'date_added'
  | 'date_modified'
  | 'release_date'
  | 'rating'
  | 'runtime';

export type SortOrder = 'asc' | 'desc';

export type LibraryViewMode = 'grid' | 'compact' | 'detail';

export interface MediaServer {
  id: string;
  name: string;
  server_type: MediaServerType;
  base_url: string;
  external_server_id?: string | null;
  server_version?: string | null;
  user_id?: string | null;
  username?: string | null;
  created_at: string;
  updated_at: string;
}

export interface Library {
  server_id: string;
  server_type: MediaServerType;
  external_id: string;
  name: string;
  collection_type: string;
  item_count?: number | null;
  has_image: boolean;
}

export type MediaItemType = 'folder' | 'movie' | 'series' | 'season' | 'episode' | 'video' | 'other';

export interface VideoStream {
  index: number;
  codec: string;
  profile?: string | null;
  width: number;
  height: number;
  frame_rate?: number | null;
  bitrate_bps?: number | null;
  bit_depth?: number | null;
  is_hdr: boolean;
  is_default: boolean;
}

export interface AudioStream {
  index: number;
  codec: string;
  channels?: number | null;
  sample_rate?: number | null;
  bitrate_bps?: number | null;
  language?: string | null;
  title?: string | null;
  is_default: boolean;
}

export interface SubtitleStream {
  index: number;
  codec: string;
  language?: string | null;
  title?: string | null;
  is_default: boolean;
  is_forced: boolean;
  is_external: boolean;
  is_text_based: boolean;
}

export interface MediaSource {
  external_id: string;
  name?: string | null;
  container: string;
  size_bytes?: number | null;
  bitrate_bps?: number | null;
  duration_secs?: number | null;
  supports_direct_play: boolean;
  video_streams: VideoStream[];
  audio_streams: AudioStream[];
  subtitle_streams: SubtitleStream[];
}

export interface MediaItem {
  server_id: string;
  server_type: MediaServerType;
  external_id: string;
  title: string;
  original_title?: string | null;
  item_type: MediaItemType;
  overview?: string | null;
  year?: number | null;
  rating?: number | null;
  runtime_secs?: number | null;
  resume_position_secs?: number | null;
  watched: boolean;
  series_name?: string | null;
  series_id?: string | null;
  season_number?: number | null;
  episode_number?: number | null;
  genres: string[];
  has_poster: boolean;
  has_backdrop: boolean;
  file_path?: string | null;
  date_added?: string | null;
  date_modified?: string | null;
  media_sources: MediaSource[];
}

export interface MediaListPage {
  items: MediaItem[];
  total_count: number;
}

export interface ClientCodecSupport {
  codec: string;
  supported: boolean;
  smooth: boolean;
  power_efficient: boolean;
}

export interface PlaybackCapabilities {
  containers: string[];
  video_codecs: ClientCodecSupport[];
  audio_codecs: string[];
  supports_mse: boolean;
  supports_hls_native: boolean;
  supports_hdr: boolean;
  max_width?: number;
  max_height?: number;
  user_agent_family?: string;
}

export type PlaybackMethod = 'direct_play' | 'remux' | 'transcode';
export type SubtitleMode = 'none' | 'sidecar_vtt' | 'burn_in';
export type AccelerationMethod = 'none' | 'vaapi' | 'qsv' | 'nvenc' | 'software';
export type DecodeMode = 'remux_copy' | 'full_hw' | 'hybrid_cpu_decode' | 'software';
export type TranscodeStatus =
  | 'preparing'
  | 'running'
  | 'completed'
  | 'failed'
  | 'cancelled'
  | 'expired';

export interface PlaybackDecision {
  method: PlaybackMethod;
  target_container: string;
  target_video_codec?: string | null;
  target_audio_codec?: string | null;
  target_max_height?: number | null;
  target_video_bitrate_kbps?: number | null;
  subtitle_mode: SubtitleMode;
  selected_audio_stream_index?: number | null;
  selected_subtitle_stream_index?: number | null;
  acceleration: AccelerationMethod;
  reason: string;
  explanation: string;
}

export interface SubtitleTrackInfo {
  stream_index: number;
  language?: string | null;
  title?: string | null;
  codec: string;
  is_default: boolean;
  is_forced: boolean;
  is_text_based: boolean;
  url?: string | null;
}

export interface PlaybackSession {
  session_id: string;
  server_id: string;
  server_type: MediaServerType;
  external_item_id: string;
  media_source_id: string;
  decision: PlaybackDecision;
  stream_type: 'native' | 'hls';
  playback_url: string;
  transcode_job_id?: string | null;
  decode_mode?: DecodeMode | null;
  fallback_used?: boolean;
  subtitles: SubtitleTrackInfo[];
  audio_tracks: AudioStream[];
  duration_secs?: number | null;
  start_position_secs: number;
  created_at: string;
}

export interface HardwareDevice {
  kind: AccelerationMethod;
  device_path?: string | null;
  vendor: string;
  name: string;
  available: boolean;
  verified: boolean;
  supported_encoders: string[];
  supported_decoders: string[];
  notes?: string | null;
}

export interface HardwareReport {
  ffmpeg_version?: string | null;
  ffmpeg_license_note: string;
  hwaccels: string[];
  devices: HardwareDevice[];
  recommended_acceleration: AccelerationMethod;
  probed_at: string;
}

export interface TranscodeJob {
  job_id: string;
  session_id: string;
  source_ref: string;
  status: TranscodeStatus;
  active_acceleration: AccelerationMethod;
  decode_mode: DecodeMode;
  fallback_used: boolean;
  progress_percent?: number | null;
  pid?: number | null;
  exit_code?: number | null;
  error_details?: string | null;
  started_at: string;
  updated_at: string;
}

export interface AppSettings {
  prefer_direct_play: boolean;
  prefer_hardware_accel: boolean;
  allow_software_fallback: boolean;
  max_transcode_height: number;
  max_video_bitrate_kbps: number;
  default_subtitle_language: string;
  default_audio_language: string;
  subtitle_font_size: number;
}

export interface FframesClipInfo {
  filename: string;
  preset: 'cinema-intro' | 'av-sync' | 'upload' | string;
  title: string;
  subtitle: string;
  duration_secs: number;
  size_bytes: number;
  playback_url: string;
  download_url: string;
  poster_url?: string | null;
  subtitle_url?: string | null;
  created_at: string;
}

export interface FframesStatus {
  available: boolean;
  policy_note: string;
  clips: FframesClipInfo[];
}

export interface PlaybackHistoryItem {
  session_id: string;
  server_id: string;
  external_item_id: string;
  title: string;
  method: string;
  reason: string;
  position_secs: number;
  duration_secs?: number | null;
  updated_at: string;
}

export interface MediaRootInfo {
  id: string;
  name: string;
  exists: boolean;
  writable: boolean;
}

export type FileEntryKind = 'folder' | 'video' | 'audio' | 'subtitle' | 'image' | 'other';

export interface FileEntryInfo {
  name: string;
  rel_path: string;
  is_dir: boolean;
  size_bytes: number;
  modified_at?: string | null;
  kind: FileEntryKind;
  extension?: string | null;
  stream_url?: string | null;
}

export interface FileListResponse {
  root_id: string;
  root_name: string;
  current_path: string;
  parent_path?: string | null;
  entries: FileEntryInfo[];
}
