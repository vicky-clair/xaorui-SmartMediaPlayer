//! 播放决策引擎（Direct Play -> Remux -> Transcode）。
//! 综合容器、音视频编码、字幕渲染方式、分辨率、码率与服务端硬件加速能力输出可观测策略。

use serde::{Deserialize, Serialize};
use smp_core::{
    AccelerationMethod, AppSettings, DecisionReason, HardwareReport, MediaSource,
    PlaybackCapabilities, PlaybackDecision, PlaybackMethod, SubtitleMode, SubtitleStream,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DecisionRequest {
    pub audio_stream_index: Option<i32>,
    pub subtitle_stream_index: Option<i32>,
    pub force_method: Option<PlaybackMethod>,
    pub max_height: Option<u32>,
    pub max_bitrate_kbps: Option<u32>,
    pub burn_in_subtitle: bool,
}

/// 标准化容器名称（如 m4v/mov -> mp4，matroska -> mkv）。
pub fn normalize_container(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "mp4" | "m4v" | "mov" | "mov,mp4,m4a,3gp,3g2,mj2" => "mp4".into(),
        "webm" => "webm".into(),
        "mkv" | "matroska" | "matroska,webm" => "mkv".into(),
        "ts" | "m2ts" | "mpegts" => "mpegts".into(),
        other => other.to_string(),
    }
}

/// 标准化视频编码名称（如 avc1/x264 -> h264，h265/hvc1 -> hevc）。
pub fn normalize_video_codec(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "h264" | "avc" | "avc1" | "x264" => "h264".into(),
        "hevc" | "h265" | "hvc1" | "hev1" | "x265" => "hevc".into(),
        "vp9" | "vp09" => "vp9".into(),
        "vp8" => "vp8".into(),
        "av1" | "av01" => "av1".into(),
        "mpeg2" | "mpeg2video" => "mpeg2".into(),
        "mpeg4" | "xvid" | "divx" => "mpeg4".into(),
        other => other.to_string(),
    }
}

/// 标准化音频编码名称（如 mp4a -> aac，dca -> dts）。
pub fn normalize_audio_codec(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "aac" | "mp4a" | "aac_latm" => "aac".into(),
        "mp3" | "mp3float" => "mp3".into(),
        "opus" => "opus".into(),
        "vorbis" => "vorbis".into(),
        "flac" => "flac".into(),
        "ac3" | "a52" => "ac3".into(),
        "eac3" | "ec3" => "eac3".into(),
        "dts" | "dca" => "dts".into(),
        "truehd" => "truehd".into(),
        other => other.to_string(),
    }
}

fn client_supports_container(caps: &PlaybackCapabilities, container: &str) -> bool {
    caps.containers
        .iter()
        .any(|c| normalize_container(c) == container)
}

fn client_supports_video(caps: &PlaybackCapabilities, codec: &str) -> bool {
    caps.video_codecs
        .iter()
        .any(|c| normalize_video_codec(&c.codec) == codec && c.supported)
}

fn client_supports_audio(caps: &PlaybackCapabilities, codec: &str) -> bool {
    caps.audio_codecs
        .iter()
        .any(|c| normalize_audio_codec(c) == codec)
}

fn select_server_acceleration(
    hw: Option<&HardwareReport>,
    settings: &AppSettings,
) -> AccelerationMethod {
    if !settings.prefer_hardware_accel {
        return AccelerationMethod::Software;
    }
    match hw {
        Some(report) => report.recommended_acceleration,
        None => AccelerationMethod::Software,
    }
}

/// 核心播放策略评估入口：
/// 优先 Direct Play，其次无损视频拷贝 Remux，仅在必要时触发硬件/软件转码。
pub fn decide_playback(
    source: &MediaSource,
    client_caps: &PlaybackCapabilities,
    hw: Option<&HardwareReport>,
    settings: &AppSettings,
    req: &DecisionRequest,
) -> PlaybackDecision {
    let container = normalize_container(&source.container);
    let video = source
        .video_streams
        .iter()
        .find(|v| v.is_default)
        .or_else(|| source.video_streams.first());

    let audio = req
        .audio_stream_index
        .and_then(|idx| source.audio_streams.iter().find(|a| a.index == idx))
        .or_else(|| source.audio_streams.iter().find(|a| a.is_default))
        .or_else(|| source.audio_streams.first());

    let subtitle = req
        .subtitle_stream_index
        .and_then(|idx| source.subtitle_streams.iter().find(|s| s.index == idx));

    let selected_audio_idx = audio.map(|a| a.index);
    let selected_sub_idx = subtitle.map(|s| s.index);

    let video_codec = video
        .map(|v| normalize_video_codec(&v.codec))
        .unwrap_or_else(|| "unknown".into());
    let audio_codec = audio
        .map(|a| normalize_audio_codec(&a.codec))
        .unwrap_or_else(|| "aac".into());

    let effective_max_height = req
        .max_height
        .or(client_caps.max_height)
        .unwrap_or(settings.max_transcode_height);
    let effective_max_bitrate_kbps = req
        .max_bitrate_kbps
        .unwrap_or(settings.max_video_bitrate_kbps);

    let needs_sub_burn_in = match subtitle {
        Some(sub) => {
            req.burn_in_subtitle
                || SubtitleStream::codec_is_image_based(&sub.codec)
                || !sub.is_text_based
        }
        None => false,
    };

    let subtitle_mode = match subtitle {
        None => SubtitleMode::None,
        Some(_) if needs_sub_burn_in => SubtitleMode::BurnIn,
        Some(_) => SubtitleMode::SidecarVtt,
    };

    let accel = select_server_acceleration(hw, settings);

    // 1. Explicit user override to Transcode
    if req.force_method == Some(PlaybackMethod::Transcode) {
        return PlaybackDecision {
            method: PlaybackMethod::Transcode,
            target_container: "hls".into(),
            target_video_codec: Some("h264".into()),
            target_audio_codec: Some("aac".into()),
            target_max_height: Some(effective_max_height),
            target_video_bitrate_kbps: Some(effective_max_bitrate_kbps),
            subtitle_mode,
            selected_audio_stream_index: selected_audio_idx,
            selected_subtitle_stream_index: selected_sub_idx,
            acceleration: accel,
            reason: DecisionReason::UserForcedTranscode,
            explanation: format!(
                "Transcoding to H.264/AAC HLS ({effective_max_height}p max) per user selection using {:?}.",
                accel
            ),
        };
    }

    // 2. Image-based subtitles or forced burn-in require video transcode
    if needs_sub_burn_in {
        return PlaybackDecision {
            method: PlaybackMethod::Transcode,
            target_container: "hls".into(),
            target_video_codec: Some("h264".into()),
            target_audio_codec: Some("aac".into()),
            target_max_height: Some(effective_max_height),
            target_video_bitrate_kbps: Some(effective_max_bitrate_kbps),
            subtitle_mode: SubtitleMode::BurnIn,
            selected_audio_stream_index: selected_audio_idx,
            selected_subtitle_stream_index: selected_sub_idx,
            acceleration: accel,
            reason: DecisionReason::ImageSubtitleRequiresBurnIn,
            explanation: format!(
                "Selected subtitle stream requires burn-in; transcoding video to H.264 using {:?}.",
                accel
            ),
        };
    }

    // 3. Check video codec support
    let video_supported = client_supports_video(client_caps, &video_codec);
    if !video_supported {
        return PlaybackDecision {
            method: PlaybackMethod::Transcode,
            target_container: "hls".into(),
            target_video_codec: Some("h264".into()),
            target_audio_codec: Some("aac".into()),
            target_max_height: Some(effective_max_height),
            target_video_bitrate_kbps: Some(effective_max_bitrate_kbps),
            subtitle_mode,
            selected_audio_stream_index: selected_audio_idx,
            selected_subtitle_stream_index: selected_sub_idx,
            acceleration: accel,
            reason: DecisionReason::VideoCodecUnsupported,
            explanation: format!(
                "Client browser does not report support for video codec '{video_codec}'; transcoding to H.264 using {:?}.",
                accel
            ),
        };
    }

    // 4. Check explicit resolution / bitrate constraints requested by user
    if let (Some(v), Some(req_h)) = (video, req.max_height) {
        if v.height > req_h {
            return PlaybackDecision {
                method: PlaybackMethod::Transcode,
                target_container: "hls".into(),
                target_video_codec: Some("h264".into()),
                target_audio_codec: Some("aac".into()),
                target_max_height: Some(req_h),
                target_video_bitrate_kbps: Some(effective_max_bitrate_kbps),
                subtitle_mode,
                selected_audio_stream_index: selected_audio_idx,
                selected_subtitle_stream_index: selected_sub_idx,
                acceleration: accel,
                reason: DecisionReason::ResolutionExceedsLimit,
                explanation: format!(
                    "Source height {}p exceeds requested {}p quality limit; transcoding with {:?}.",
                    v.height, req_h, accel
                ),
            };
        }
    }

    if let (Some(src_bps), Some(req_kbps)) = (source.bitrate_bps, req.max_bitrate_kbps) {
        if src_bps > u64::from(req_kbps) * 1000 {
            return PlaybackDecision {
                method: PlaybackMethod::Transcode,
                target_container: "hls".into(),
                target_video_codec: Some("h264".into()),
                target_audio_codec: Some("aac".into()),
                target_max_height: Some(effective_max_height),
                target_video_bitrate_kbps: Some(req_kbps),
                subtitle_mode,
                selected_audio_stream_index: selected_audio_idx,
                selected_subtitle_stream_index: selected_sub_idx,
                acceleration: accel,
                reason: DecisionReason::BitrateExceedsLimit,
                explanation: format!(
                    "Source bitrate ({} kbps) exceeds requested {} kbps limit; transcoding with {:?}.",
                    src_bps / 1000,
                    req_kbps,
                    accel
                ),
            };
        }
    }

    // 5. Check container & audio compatibility for Direct Play vs Remux
    let container_ok = client_supports_container(client_caps, &container);
    let audio_ok = audio.is_none() || client_supports_audio(client_caps, &audio_codec);
    let default_audio_selected = match (audio, source.audio_streams.first()) {
        (Some(sel), Some(first)) => sel.index == first.index || source.audio_streams.len() <= 1,
        _ => true,
    };

    // If user explicitly switched to a non-default audio track in a container where native <video>
    // does not expose audioTracks cleanly in Chromium/Edge, remuxing selects the exact audio stream!
    let audio_track_switch_needs_remux = !default_audio_selected;

    let force_remux = req.force_method == Some(PlaybackMethod::Remux);

    if settings.prefer_direct_play
        && source.supports_direct_play
        && !force_remux
        && container_ok
        && audio_ok
        && !audio_track_switch_needs_remux
    {
        return PlaybackDecision {
            method: PlaybackMethod::DirectPlay,
            target_container: container.clone(),
            target_video_codec: None,
            target_audio_codec: None,
            target_max_height: None,
            target_video_bitrate_kbps: None,
            subtitle_mode,
            selected_audio_stream_index: selected_audio_idx,
            selected_subtitle_stream_index: selected_sub_idx,
            acceleration: AccelerationMethod::None,
            reason: DecisionReason::ClientCompatibleDirectPlay,
            explanation: format!(
                "Direct Play: browser supports container '{container}', video '{video_codec}', and audio '{audio_codec}'."
            ),
        };
    }

    // Remux preserves the original encoded video stream without re-encoding!
    let target_audio = if audio_ok { None } else { Some("aac".into()) };
    let (reason, explanation) = if force_remux {
        (
            DecisionReason::UserForcedRemux,
            format!("Remuxing '{container}' to HLS keeping original '{video_codec}' video stream per user selection."),
        )
    } else if !source.supports_direct_play {
        (
            DecisionReason::SourceDoesNotSupportDirectPlay,
            format!("Source does not allow Direct Play; remuxing '{video_codec}' into HLS."),
        )
    } else if !container_ok && !audio_ok {
        (
            DecisionReason::ContainerAndAudioRequireRemux,
            format!("Container '{container}' and audio '{audio_codec}' are not natively playable; remuxing video '{video_codec}' (copy) with AAC audio into HLS."),
        )
    } else if !container_ok {
        (
            DecisionReason::ContainerRequiresRemux,
            format!("Container '{container}' requires remuxing into HLS while preserving original '{video_codec}' video."),
        )
    } else {
        (
            DecisionReason::AudioCodecRequiresRemux,
            format!("Audio codec '{audio_codec}' (or non-default track selection) requires remuxing to AAC while preserving original '{video_codec}' video."),
        )
    };

    PlaybackDecision {
        method: PlaybackMethod::Remux,
        target_container: "hls".into(),
        target_video_codec: None,
        target_audio_codec: target_audio,
        target_max_height: None,
        target_video_bitrate_kbps: None,
        subtitle_mode,
        selected_audio_stream_index: selected_audio_idx,
        selected_subtitle_stream_index: selected_sub_idx,
        acceleration: AccelerationMethod::None,
        reason,
        explanation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use smp_core::{AudioStream, ClientCodecSupport, HardwareDevice, VideoStream};

    fn sample_source(
        container: &str,
        vcodec: &str,
        acodec: &str,
        sub: Option<(&str, bool)>,
    ) -> MediaSource {
        MediaSource {
            external_id: "src-1".into(),
            name: None,
            container: container.into(),
            size_bytes: Some(100_000_000),
            bitrate_bps: Some(6_000_000),
            duration_secs: Some(120.0),
            supports_direct_play: true,
            streams: vec![],
            video_streams: vec![VideoStream {
                index: 0,
                codec: vcodec.into(),
                profile: None,
                width: 1920,
                height: 1080,
                frame_rate: Some(24.0),
                bitrate_bps: Some(5_500_000),
                bit_depth: Some(8),
                color_space: None,
                color_transfer: None,
                is_hdr: false,
                is_default: true,
            }],
            audio_streams: vec![AudioStream {
                index: 1,
                codec: acodec.into(),
                channels: Some(2),
                sample_rate: Some(48000),
                bitrate_bps: Some(192_000),
                language: Some("eng".into()),
                title: Some("English".into()),
                is_default: true,
            }],
            subtitle_streams: sub
                .map(|(codec, is_text)| {
                    vec![SubtitleStream {
                        index: 2,
                        codec: codec.into(),
                        language: Some("chi".into()),
                        title: Some("Chinese".into()),
                        is_default: true,
                        is_forced: false,
                        is_external: false,
                        is_text_based: is_text,
                        external_path: None,
                    }]
                })
                .unwrap_or_default(),
            direct_stream_path: None,
        }
    }

    fn mock_vaapi_hw() -> HardwareReport {
        HardwareReport {
            ffmpeg_version: Some("7.1".into()),
            ffmpeg_license_note: "open".into(),
            hwaccels: vec!["vaapi".into()],
            devices: vec![HardwareDevice {
                kind: AccelerationMethod::Vaapi,
                device_path: Some("/dev/dri/renderD128".into()),
                vendor: "Intel".into(),
                name: "Intel VAAPI".into(),
                available: true,
                verified: true,
                supported_encoders: vec!["h264_vaapi".into()],
                supported_decoders: vec!["h264".into()],
                notes: None,
            }],
            recommended_acceleration: AccelerationMethod::Vaapi,
            probed_at: Utc::now(),
        }
    }

    #[test]
    fn mp4_h264_aac_srt_uses_direct_play_with_sidecar_vtt() {
        let src = sample_source("mp4", "h264", "aac", Some(("srt", true)));
        let caps = PlaybackCapabilities::default();
        let d = decide_playback(
            &src,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest {
                subtitle_stream_index: Some(2),
                ..Default::default()
            },
        );
        assert_eq!(d.method, PlaybackMethod::DirectPlay);
        assert_eq!(d.reason, DecisionReason::ClientCompatibleDirectPlay);
        assert_eq!(d.subtitle_mode, SubtitleMode::SidecarVtt);
    }

    #[test]
    fn mkv_h264_ac3_uses_remux_without_video_reencode() {
        let src = sample_source("mkv", "h264", "ac3", None);
        let caps = PlaybackCapabilities::default();
        let d = decide_playback(
            &src,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d.method, PlaybackMethod::Remux);
        assert_eq!(d.reason, DecisionReason::ContainerAndAudioRequireRemux);
        assert_eq!(d.target_video_codec, None);
        assert_eq!(d.target_audio_codec.as_deref(), Some("aac"));
    }

    #[test]
    fn mkv_hevc_without_browser_hevc_transcodes_with_vaapi() {
        let src = sample_source("mkv", "hevc", "aac", None);
        let caps = PlaybackCapabilities::default(); // no hevc
        let d = decide_playback(
            &src,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d.method, PlaybackMethod::Transcode);
        assert_eq!(d.reason, DecisionReason::VideoCodecUnsupported);
        assert_eq!(d.acceleration, AccelerationMethod::Vaapi);
    }

    #[test]
    fn mkv_hevc_with_browser_hevc_uses_remux() {
        let src = sample_source("mkv", "hevc", "aac", None);
        let mut caps = PlaybackCapabilities::default();
        caps.video_codecs.push(ClientCodecSupport {
            codec: "hevc".into(),
            supported: true,
            smooth: true,
            power_efficient: true,
        });
        let d = decide_playback(
            &src,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d.method, PlaybackMethod::Remux);
        assert_eq!(d.reason, DecisionReason::ContainerRequiresRemux);
        assert_eq!(d.target_video_codec, None);
    }

    #[test]
    fn pgs_image_subtitle_forces_transcode_burn_in() {
        let src = sample_source("mp4", "h264", "aac", Some(("hdmv_pgs_subtitle", false)));
        let caps = PlaybackCapabilities::default();
        let d = decide_playback(
            &src,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest {
                subtitle_stream_index: Some(2),
                ..Default::default()
            },
        );
        assert_eq!(d.method, PlaybackMethod::Transcode);
        assert_eq!(d.reason, DecisionReason::ImageSubtitleRequiresBurnIn);
        assert_eq!(d.subtitle_mode, SubtitleMode::BurnIn);
    }
}
