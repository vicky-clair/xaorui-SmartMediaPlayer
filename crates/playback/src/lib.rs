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

/// 标准化容器名称（如 m4v/mov -> mp4，matroska -> mkv，rmvb -> rm，asf -> wmv）。
pub fn normalize_container(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "mp4" | "m4v" | "mov" | "mov,mp4,m4a,3gp,3g2,mj2" => "mp4".into(),
        "webm" => "webm".into(),
        "mkv" | "matroska" | "matroska,webm" => "mkv".into(),
        "ts" | "m2ts" | "mts" | "mpegts" => "mpegts".into(),
        "flv" | "f4v" => "flv".into(),
        "avi" | "divx" => "avi".into(),
        "rm" | "rmvb" | "realmedia" => "rm".into(),
        "wmv" | "asf" => "wmv".into(),
        "ogg" | "ogv" | "ogm" => "ogg".into(),
        "mpg" | "mpeg" | "vob" | "m2v" => "mpeg".into(),
        "3gp" | "3g2" => "3gp".into(),
        other => other.to_string(),
    }
}

/// 标准化视频编码名称（如 avc1/x264 -> h264，h265/hvc1 -> hevc，xvid/divx -> mpeg4）。
pub fn normalize_video_codec(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "h264" | "avc" | "avc1" | "x264" => "h264".into(),
        "hevc" | "h265" | "hvc1" | "hev1" | "x265" => "hevc".into(),
        "vp9" | "vp09" => "vp9".into(),
        "vp8" => "vp8".into(),
        "av1" | "av01" => "av1".into(),
        "mpeg2" | "mpeg2video" => "mpeg2".into(),
        "mpeg4" | "xvid" | "divx" | "mp4v" => "mpeg4".into(),
        other => other.to_string(),
    }
}

/// 标准化音频编码名称（如 mp4a -> aac，dca -> dts，pcm_* -> pcm）。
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
        "lpcm" => "pcm".into(),
        other if other.starts_with("pcm_") => "pcm".into(),
        other => other.to_string(),
    }
}

/// 校验视频编码的 Profile 与色深是否被桌面浏览器原生解码器支持：
/// - H.264：Chrome / Edge 不支持 10-bit（High 10）、4:4:4（High 4:4:4 Predictive）与 4:2:2；
/// - HEVC / AV1：现代桌面 GPU 与 Win11 Edge/Chrome 普遍原生硬解 Main 10（10-bit 4:2:0），
///   但仍不支持 4:4:4 / 4:2:2（Rext）或 12-bit（bit_depth > 10），命中时触发服务端转码为标准 8-bit H.264。
fn video_profile_supported_by_browser(
    video_codec: &str,
    video: Option<&smp_core::VideoStream>,
) -> bool {
    let Some(v) = video else {
        return true;
    };
    let prof_lower = v.profile.as_deref().map(|s| s.to_ascii_lowercase());
    let has_non_420 = prof_lower.as_deref().is_some_and(|p| {
        p.contains("4:4:4")
            || p.contains("444")
            || p.contains("4:2:2")
            || p.contains("422")
            || p.contains("rext")
    });
    match video_codec {
        "h264" => {
            if v.bit_depth.unwrap_or(8) > 8 || has_non_420 {
                return false;
            }
            if let Some(ref p) = prof_lower {
                if p.contains("high 10") || p.contains("high10") || p.contains("hi10") {
                    return false;
                }
            }
            true
        }
        "hevc" | "av1" => {
            // 保留 Main 10 (10-bit 4:2:0) 原生硬解，仅拦截 12-bit 与 4:2:2 / 4:4:4 / Rext
            if v.bit_depth.unwrap_or(8) > 10 || has_non_420 {
                return false;
            }
            true
        }
        _ => true,
    }
}

/// 统一判定无损 Remux HLS 时是否必须使用 fMP4（`init.mp4` + `.m4s`）分片封装。
pub fn remux_uses_fmp4(video_codec: &str) -> bool {
    matches!(
        normalize_video_codec(video_codec).as_str(),
        "hevc" | "av1" | "vp9"
    )
}

/// 判断封装容器是否适合无损拷贝（`-c:v copy`）重封装为 HLS。
/// 老旧容器（avi/rm/wmv/ogg/mpeg/3gp）普遍存在打包 B 帧、非单调 DTS 或变帧率，
/// 直接拷贝进 MPEG-TS 极易触发 Shaka 3015 或花屏卡顿，转码输出标准 HLS 反而更流畅稳定。
fn container_supports_hls_remux(container: &str) -> bool {
    !matches!(container, "avi" | "rm" | "wmv" | "ogg" | "mpeg" | "3gp")
}

/// 判断音频编码是否可安全 `-c:a copy` 写入 HLS 切片并被 Chrome/Edge MSE 稳定解码。
/// Opus/FLAC/Vorbis/AC3/DTS/TrueHD/WMA/Cook 直接写入 MPEG-TS HLS 会导致静音或 MSE 报错，
/// 在 Remux 阶段以极低 CPU 开销转为标准 AAC 即可保证所有非 MP4 视频声音正常。
fn audio_safe_for_hls_copy(audio_codec: &str, use_fmp4: bool) -> bool {
    match audio_codec {
        "aac" => true,
        "mp3" => !use_fmp4,
        _ => false,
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

    let settings_height = settings.max_transcode_height.max(144);
    let effective_max_height = match req.max_height {
        Some(h) => h.max(144),
        None => client_caps
            .max_height
            .map(|c| c.max(144).min(settings_height))
            .unwrap_or(settings_height),
    };
    let effective_max_bitrate_kbps = req
        .max_bitrate_kbps
        .unwrap_or(settings.max_video_bitrate_kbps)
        .max(300);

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

    // 3. 校验浏览器视频编码及 Profile/色深支持（拦截 H.264 4:4:4 / 4:2:2 / 10-bit）
    let video_supported = client_supports_video(client_caps, &video_codec);
    let profile_supported = video_profile_supported_by_browser(&video_codec, video);
    if !video_supported || !profile_supported {
        let explanation = if !video_supported {
            format!(
                "Client browser does not report support for video codec '{video_codec}'; transcoding to H.264 using {:?}.",
                accel
            )
        } else {
            let prof_desc = video
                .and_then(|v| v.profile.as_deref())
                .unwrap_or("non-standard profile");
            let depth = video.and_then(|v| v.bit_depth).unwrap_or(8);
            format!(
                "Video '{video_codec}' ({prof_desc}, {depth}-bit) is not reliably decoded by desktop browsers; transcoding to standard 8-bit H.264 using {:?}.",
                accel
            )
        };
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
            explanation,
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

    // 老旧容器（如 AVI/RM/WMV/OGG/MPG）即使内含 H.264 也常有打包 B 帧或时间戳乱序，
    // 未显式强制 Remux 时直接走硬件/软件转码生成规范 HLS 切片，显著降低卡顿与 3015 报错。
    if !container_supports_hls_remux(&container) && !force_remux {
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
            reason: DecisionReason::LegacyContainerRequiresTranscode,
            explanation: format!(
                "Legacy container '{container}' is unsafe for stream-copy HLS remux; transcoding cleanly to H.264/AAC using {:?}.",
                accel
            ),
        };
    }

    // Remux 保留原始视频流不做重编码；仅对 HLS 切片中浏览器 MSE 原生支持的音频（AAC / TS内MP3）零拷贝，
    // 其余音轨（Opus/FLAC/Vorbis/AC3/DTS/TrueHD/PCM 等）自动转为标准 AAC，彻底避免无声或 MSE 报错。
    let remux_fmp4 = remux_uses_fmp4(&video_codec);
    let hls_audio_copy_ok = audio.is_none() || audio_safe_for_hls_copy(&audio_codec, remux_fmp4);
    let target_audio = if hls_audio_copy_ok {
        None
    } else {
        Some("aac".into())
    };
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
    } else if !container_ok && !hls_audio_copy_ok {
        (
            DecisionReason::ContainerAndAudioRequireRemux,
            format!("Container '{container}' and audio '{audio_codec}' require HLS remux; copying video '{video_codec}' with AAC audio."),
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

    #[test]
    fn mp4_h264_high_444_or_10bit_forces_transcode() {
        let mut src_444 = sample_source("mp4", "h264", "aac", None);
        src_444.video_streams[0].profile = Some("High 4:4:4 Predictive".into());
        let caps = PlaybackCapabilities::default();
        let d = decide_playback(
            &src_444,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d.method, PlaybackMethod::Transcode);
        assert_eq!(d.reason, DecisionReason::VideoCodecUnsupported);
        assert_eq!(d.acceleration, AccelerationMethod::Vaapi);

        let mut src_10bit = sample_source("mp4", "h264", "aac", None);
        src_10bit.video_streams[0].bit_depth = Some(10);
        src_10bit.video_streams[0].profile = Some("High 10".into());
        let d10 = decide_playback(
            &src_10bit,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d10.method, PlaybackMethod::Transcode);
        assert_eq!(d10.reason, DecisionReason::VideoCodecUnsupported);
    }

    #[test]
    fn hevc_main10_remuxes_while_hevc_444_or_12bit_transcodes() {
        let mut caps = PlaybackCapabilities::default();
        caps.video_codecs.push(ClientCodecSupport {
            codec: "hevc".into(),
            supported: true,
            smooth: true,
            power_efficient: true,
        });

        // HEVC Main 10 (10-bit 4:2:0) 应允许无损 fMP4 Remux，不强行转码
        let mut main10 = sample_source("mkv", "hevc", "aac", None);
        main10.video_streams[0].bit_depth = Some(10);
        main10.video_streams[0].profile = Some("Main 10".into());
        let d_m10 = decide_playback(
            &main10,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d_m10.method, PlaybackMethod::Remux);

        // HEVC Rext 4:4:4 或 12-bit 浏览器无法硬解，应拦截转码
        let mut hevc_444 = sample_source("mkv", "hevc", "aac", None);
        hevc_444.video_streams[0].bit_depth = Some(10);
        hevc_444.video_streams[0].profile = Some("Rext 4:4:4".into());
        let d_444 = decide_playback(
            &hevc_444,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d_444.method, PlaybackMethod::Transcode);

        let mut hevc_12 = sample_source("mkv", "hevc", "aac", None);
        hevc_12.video_streams[0].bit_depth = Some(12);
        hevc_12.video_streams[0].profile = Some("Main 12".into());
        let d_12 = decide_playback(
            &hevc_12,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d_12.method, PlaybackMethod::Transcode);
    }

    #[test]
    fn mkv_h264_opus_and_flac_remux_converts_audio_to_aac() {
        let caps = PlaybackCapabilities::default(); // 默认包含 opus 与 flac
        for acodec in ["opus", "flac", "vorbis", "dts", "truehd", "pcm_s16le"] {
            let src = sample_source("mkv", "h264", acodec, None);
            let d = decide_playback(
                &src,
                &caps,
                Some(&mock_vaapi_hw()),
                &AppSettings::default(),
                &DecisionRequest::default(),
            );
            assert_eq!(d.method, PlaybackMethod::Remux, "acodec={acodec}");
            assert_eq!(d.target_video_codec, None, "acodec={acodec}");
            assert_eq!(
                d.target_audio_codec.as_deref(),
                Some("aac"),
                "acodec={acodec} must transcode to AAC for HLS"
            );
        }
    }

    #[test]
    fn legacy_containers_avi_rm_wmv_transcode_cleanly() {
        let caps = PlaybackCapabilities::default();
        // AVI 内含 H.264 也应走规范转码而非不稳定的 MPEG-TS copy
        let avi_h264 = sample_source("avi", "h264", "mp3", None);
        let d_avi = decide_playback(
            &avi_h264,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d_avi.method, PlaybackMethod::Transcode);
        assert_eq!(
            d_avi.reason,
            DecisionReason::LegacyContainerRequiresTranscode
        );

        // RM/RMVB (rv40 + cook) 与 ASF/WMV (vc1 + wmapro) 走转码
        for (cont, vc, ac) in [
            ("rmvb", "rv40", "cook"),
            ("asf", "vc1", "wmapro"),
            ("avi", "msmpeg4v3", "mp3"),
            ("ogg", "mpeg4", "vorbis"),
        ] {
            let src = sample_source(cont, vc, ac, None);
            let d = decide_playback(
                &src,
                &caps,
                Some(&mock_vaapi_hw()),
                &AppSettings::default(),
                &DecisionRequest::default(),
            );
            assert_eq!(d.method, PlaybackMethod::Transcode, "{cont}/{vc}/{ac}");
            assert_eq!(d.acceleration, AccelerationMethod::Vaapi);
        }
    }

    #[test]
    fn hdr10_hevc_prefers_passthrough_direct_play_or_remux() {
        let mut caps = PlaybackCapabilities {
            supports_hdr: false,
            ..Default::default()
        };
        caps.video_codecs.push(ClientCodecSupport {
            codec: "hevc".into(),
            supported: true,
            smooth: true,
            power_efficient: true,
        });

        // 按 ADR-0007 §2：HDR10 HEVC 在浏览器支持 HEVC 时优先直通/fMP4 Remux，由客户端 GPU 负责色调映射
        let mut hdr_mp4 = sample_source("mp4", "hevc", "aac", None);
        hdr_mp4.video_streams[0].is_hdr = true;
        hdr_mp4.video_streams[0].bit_depth = Some(10);
        hdr_mp4.video_streams[0].profile = Some("Main 10".into());
        let d_mp4 = decide_playback(
            &hdr_mp4,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d_mp4.method, PlaybackMethod::DirectPlay);

        let mut hdr_mkv = sample_source("mkv", "hevc", "aac", None);
        hdr_mkv.video_streams[0].is_hdr = true;
        hdr_mkv.video_streams[0].bit_depth = Some(10);
        hdr_mkv.video_streams[0].profile = Some("Main 10".into());
        let d_mkv = decide_playback(
            &hdr_mkv,
            &caps,
            Some(&mock_vaapi_hw()),
            &AppSettings::default(),
            &DecisionRequest::default(),
        );
        assert_eq!(d_mkv.method, PlaybackMethod::Remux);
    }
}
