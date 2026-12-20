//! 结构化 FFmpeg 命令行参数构造器。
//! 严禁拼接 Shell 字符串；按模式（Remux / VAAPI / QSV / NVENC / libx264）与字幕烧录需求安全构建参数数组。

use smp_core::{AccelerationMethod, PlaybackMethod, TranscodeTargetConfig};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct FfmpegBuildInput<'a> {
    pub source_url: &'a str,
    pub source_headers: &'a [(String, String)],
    pub source_video_codec: Option<&'a str>,
    pub source_video_profile: Option<&'a str>,
    pub source_video_bit_depth: Option<u8>,
    /// 当需要烧录文本字幕（外挂或内封 SRT/ASS/VTT）时传入缓存于 `cache/transcode/subtitles/` 的本地字幕路径，
    /// 由 libass `subtitles=` 滤镜完成硬烧录；图形字幕（PGS/VobSub/DVB）则继续走 `[0:v:0][0:s:N]overlay`。
    pub burn_in_subtitle_path: Option<&'a Path>,
    pub output_dir: &'a Path,
    pub target: &'a TranscodeTargetConfig,
    pub acceleration: AccelerationMethod,
    pub vaapi_device: Option<&'a str>,
    /// 是否启用全链路 VAAPI 硬件解码 + `scale_vaapi` 核显缩放（不支持时自动回退混合模式）
    pub vaapi_full_hwdecode: bool,
}

/// 判断源视频编码与 Profile 是否支持主流 Linux VAAPI（Intel iHD / AMD Mesa）全链路硬件解码。
/// 对老旧/罕见编码（RV40/WMV3/VC1/MSMPEG4v3/MPEG4）、AV1（JasperLake N5095A 不支持硬解）、
/// 未知编码、H.264 10-bit / 4:4:4 / 4:2:2 以及 HEVC 12-bit / 4:4:4 / 4:2:2 直接返回 false，
/// 第一时间进入「CPU 软解 + VAAPI 硬件编码」混合链路，减少 2~5 秒无效启动耗时。
pub fn codec_supports_vaapi_hwdecode(
    codec: Option<&str>,
    profile: Option<&str>,
    bit_depth: Option<u8>,
) -> bool {
    let lower = match codec.map(|s| s.trim().to_ascii_lowercase()) {
        Some(c) if !c.is_empty() => c,
        _ => return false,
    };
    let prof_lower = profile.map(|s| s.to_ascii_lowercase());
    let has_non_420 = prof_lower.as_deref().is_some_and(|p| {
        p.contains("4:4:4")
            || p.contains("444")
            || p.contains("4:2:2")
            || p.contains("422")
            || p.contains("rext")
    });
    if matches!(lower.as_str(), "h264" | "avc" | "avc1" | "x264") {
        if bit_depth.unwrap_or(8) > 8 || has_non_420 {
            return false;
        }
        if let Some(ref p) = prof_lower {
            if p.contains("high 10") || p.contains("high10") || p.contains("hi10") {
                return false;
            }
        }
        return true;
    }
    if matches!(lower.as_str(), "hevc" | "h265" | "hvc1" | "hev1" | "x265") {
        if bit_depth.unwrap_or(8) > 10 || has_non_420 {
            return false;
        }
        return true;
    }
    matches!(lower.as_str(), "vp9" | "vp09" | "mpeg2" | "mpeg2video")
}

/// 按 FFmpeg libass 滤镜语法转义字幕文件路径（防止冒号/单引号/反斜杠破坏滤镜参数）。
fn escape_ffmpeg_filter_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("\\'"),
            ',' => out.push_str("\\,"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            other => out.push(other),
        }
    }
    out
}

/// 根据目标配置与硬件加速类型构造 HLS 封装/转码 FFmpeg 参数数组（无 Shell 注入风险）。
pub fn build_hls_ffmpeg_args(input: &FfmpegBuildInput<'_>) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "warning".to_string(),
        "-nostdin".to_string(),
        "-y".to_string(),
    ];

    let is_transcode = input.target.mode == PlaybackMethod::Transcode;
    let burn_text_sub =
        is_transcode && input.target.burn_in_subtitle && input.burn_in_subtitle_path.is_some();
    let burn_image_sub = is_transcode
        && input.target.burn_in_subtitle
        && !burn_text_sub
        && input.target.subtitle_stream_index.is_some();
    let use_full_vaapi = is_transcode
        && input.acceleration == AccelerationMethod::Vaapi
        && input.vaapi_full_hwdecode
        && !burn_image_sub
        && !burn_text_sub
        && codec_supports_vaapi_hwdecode(
            input.source_video_codec,
            input.source_video_profile,
            input.source_video_bit_depth,
        );

    // Hardware device initialization before input
    if is_transcode {
        match input.acceleration {
            AccelerationMethod::Vaapi => {
                let dev = input.vaapi_device.unwrap_or("/dev/dri/renderD128");
                if use_full_vaapi {
                    args.extend([
                        "-hwaccel".into(),
                        "vaapi".into(),
                        "-hwaccel_device".into(),
                        dev.into(),
                        "-hwaccel_output_format".into(),
                        "vaapi".into(),
                    ]);
                } else {
                    args.push("-vaapi_device".into());
                    args.push(dev.into());
                }
            }
            AccelerationMethod::Qsv => {
                args.push("-init_hw_device".into());
                args.push("qsv=hw".into());
                args.push("-filter_hw_device".into());
                args.push("hw".into());
            }
            _ => {}
        }
    }

    // 兼顾起播速度与复杂封装兼容：5MB/2s 足以解析带大体积内嵌字体的动漫 MKV 及老旧 RMVB/AVI/WMV 头信息，
    // 常规流一旦识别完毕会立即结束探测；+genpts+discardcorrupt 自动补全缺失 PTS 并容忍老片局部损坏包。
    args.extend([
        "-fflags".into(),
        "+genpts+discardcorrupt".into(),
        "-probesize".into(),
        "5M".into(),
        "-analyzeduration".into(),
        "2000000".into(),
    ]);

    // Upstream HTTP reconnect flags & auth headers (structured arg, never shell-expanded)
    if input.source_url.starts_with("http://") || input.source_url.starts_with("https://") {
        args.extend([
            "-reconnect".into(),
            "1".into(),
            "-reconnect_streamed".into(),
            "1".into(),
            "-reconnect_delay_max".into(),
            "5".into(),
        ]);
        if !input.source_headers.is_empty() {
            let mut hdr_block = String::new();
            for (k, v) in input.source_headers {
                // Sanitize CRLF to prevent header injection
                let clean_k = k.replace(['\r', '\n'], "");
                let clean_v = v.replace(['\r', '\n'], "");
                hdr_block.push_str(&format!("{clean_k}: {clean_v}\r\n"));
            }
            args.push("-headers".into());
            args.push(hdr_block);
        }
    }

    // Fast input seek when starting mid-file
    if input.target.start_time_secs > 0.5 {
        args.push("-ss".into());
        args.push(format!("{:.3}", input.target.start_time_secs));
    }

    args.push("-i".into());
    args.push(input.source_url.to_string());

    // Stream mapping
    if !burn_image_sub {
        args.push("-map".into());
        args.push("0:v:0".into());
    }

    if let Some(aidx) = input.target.audio_stream_index {
        // 使用音频轨相对序号（0:a:0 / 0:a:1），避免 Jellyfin/Emby 外挂字幕占号导致 0:{global_idx}? 丢失音轨
        args.push("-map".into());
        args.push(format!("0:a:{aidx}?"));
    } else {
        args.push("-map".into());
        args.push("0:a:0?".into());
    }

    // Video encoding / copy（别名集与 smp-playback::remux_uses_fmp4 保持严格一致）
    let use_fmp4 = !is_transcode
        && matches!(
            input
                .source_video_codec
                .map(|s| s.to_ascii_lowercase())
                .as_deref(),
            Some("hevc")
                | Some("h265")
                | Some("hvc1")
                | Some("hev1")
                | Some("x265")
                | Some("av1")
                | Some("av01")
                | Some("vp9")
                | Some("vp09")
        );

    if !is_transcode {
        // Remux: copy video stream untouched!
        args.push("-c:v".into());
        args.push("copy".into());
        if use_fmp4
            && matches!(
                input
                    .source_video_codec
                    .map(|s| s.to_ascii_lowercase())
                    .as_deref(),
                Some("hevc") | Some("h265") | Some("hvc1") | Some("hev1") | Some("x265")
            )
        {
            args.push("-tag:v".into());
            args.push("hvc1".into());
        }
    } else {
        let bitrate_kbps = input
            .target
            .video_bitrate_kbps
            .unwrap_or(6000)
            .clamp(500, 25000);
        let maxrate = format!("{bitrate_kbps}k");
        let bufsize = format!("{}k", bitrate_kbps * 2);

        let scale_expr = input
            .target
            .max_height
            .map(|h| format!("scale=-2:'min(ih,{})'", h.max(144)));

        if burn_image_sub {
            let sidx = input.target.subtitle_stream_index.unwrap();
            let mut chain = format!("[0:v:0][0:s:{sidx}]overlay");
            if let Some(sc) = &scale_expr {
                chain.push(',');
                chain.push_str(sc);
            }
            match input.acceleration {
                AccelerationMethod::Vaapi => chain.push_str(",format=nv12,hwupload"),
                AccelerationMethod::Qsv => {
                    chain.push_str(",format=nv12,hwupload=extra_hw_frames=64,format=qsv")
                }
                _ => chain.push_str(",format=yuv420p"),
            }
            chain.push_str("[vout]");
            args.push("-filter_complex".into());
            args.push(chain);
            args.push("-map".into());
            args.push("[vout]".into());
        } else if use_full_vaapi {
            // 全链路 VAAPI：视频帧留在 GPU 显存内直接完成核显缩放与 NV12 转换，避免回读内存
            let vaapi_vf = match input.target.max_height {
                Some(h) => format!("scale_vaapi=w=-2:h='min(ih,{h})':format=nv12"),
                None => "scale_vaapi=format=nv12".to_string(),
            };
            args.push("-vf".into());
            args.push(vaapi_vf);
        } else {
            let mut vf_parts: Vec<String> = Vec::new();
            if let Some(sub_path) = input.burn_in_subtitle_path.filter(|_| burn_text_sub) {
                // 文本字幕硬烧录使用 libass subtitles= 滤镜（图形字幕 PGS/VobSub 走上方 overlay 分支）；
                // 当启用前置 -ss 快进起播时，先平移帧 PTS 对齐字幕绝对时间戳，烧录完再重置 PTS=0（CQR-016）。
                let seek_offset = input.target.start_time_secs;
                if seek_offset > 0.5 {
                    vf_parts.push(format!("setpts=PTS+{seek_offset:.3}/TB"));
                }
                vf_parts.push(format!(
                    "subtitles=filename='{}'",
                    escape_ffmpeg_filter_path(sub_path)
                ));
                if seek_offset > 0.5 {
                    vf_parts.push("setpts=PTS-STARTPTS".into());
                }
            }
            if let Some(sc) = scale_expr {
                vf_parts.push(sc);
            }
            match input.acceleration {
                AccelerationMethod::Vaapi => {
                    vf_parts.push("format=nv12".into());
                    vf_parts.push("hwupload".into());
                }
                AccelerationMethod::Qsv => {
                    vf_parts.push("format=nv12".into());
                    vf_parts.push("hwupload=extra_hw_frames=64".into());
                    vf_parts.push("format=qsv".into());
                }
                _ => {
                    vf_parts.push("format=yuv420p".into());
                }
            }
            args.push("-vf".into());
            args.push(vf_parts.join(","));
        }

        match input.acceleration {
            AccelerationMethod::Vaapi => {
                // Open-source Intel iHD (e.g. JasperLake without non-free HuC) and Mesa VAAPI
                // universally support CQP mode on h264_vaapi without requiring proprietary HuC firmware.
                let qp = if bitrate_kbps <= 2000 {
                    "28"
                } else if bitrate_kbps <= 5000 {
                    "24"
                } else {
                    "21"
                };
                args.extend([
                    "-c:v".into(),
                    "h264_vaapi".into(),
                    "-rc_mode".into(),
                    "CQP".into(),
                    "-qp".into(),
                    qp.into(),
                    "-g".into(),
                    "48".into(),
                    "-keyint_min".into(),
                    "48".into(),
                ]);
            }
            AccelerationMethod::Qsv => {
                args.extend([
                    "-c:v".into(),
                    "h264_qsv".into(),
                    "-preset".into(),
                    "veryfast".into(),
                    "-b:v".into(),
                    maxrate.clone(),
                    "-maxrate".into(),
                    maxrate,
                    "-bufsize".into(),
                    bufsize,
                    "-g".into(),
                    "60".into(),
                ]);
            }
            AccelerationMethod::Nvenc => {
                args.extend([
                    "-c:v".into(),
                    "h264_nvenc".into(),
                    "-preset".into(),
                    "p4".into(),
                    "-b:v".into(),
                    maxrate.clone(),
                    "-maxrate".into(),
                    maxrate,
                    "-bufsize".into(),
                    bufsize,
                    "-g".into(),
                    "60".into(),
                ]);
            }
            AccelerationMethod::Software | AccelerationMethod::None => {
                args.extend([
                    "-c:v".into(),
                    "libx264".into(),
                    "-preset".into(),
                    "veryfast".into(),
                    "-profile:v".into(),
                    "high".into(),
                    "-level".into(),
                    "4.1".into(),
                    "-crf".into(),
                    "21".into(),
                    "-maxrate".into(),
                    maxrate,
                    "-bufsize".into(),
                    bufsize,
                    "-g".into(),
                    "60".into(),
                    "-keyint_min".into(),
                    "60".into(),
                    "-sc_threshold".into(),
                    "0".into(),
                ]);
            }
        }
    }

    // Audio codec handling
    match input.target.audio_codec.as_deref() {
        None if !is_transcode => {
            args.push("-c:a".into());
            args.push("copy".into());
        }
        _ => {
            // 对重编码音频启用异步重采样平滑对齐，确保变帧率 RMVB/WMV/AVI/FLV 音画长期同步
            args.extend([
                "-c:a".into(),
                "aac".into(),
                "-ac".into(),
                "2".into(),
                "-b:a".into(),
                "192k".into(),
                "-ar".into(),
                "48000".into(),
                "-af".into(),
                "aresample=async=1:first_pts=0".into(),
            ]);
        }
    }

    // Disable subtitle streams inside HLS segments (text subs delivered as WebVTT sidecar)
    args.push("-sn".into());

    // Machine-readable progress output on stdout
    args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into()]);

    // 增大复用队列并防止 -ss 跳转后首包负 DTS/PTS，避免高码率 MKV 或交错不良的 AVI/RMVB 溢出报错或触发 Shaka 3015
    args.extend([
        "-max_muxing_queue_size".into(),
        "4096".into(),
        "-avoid_negative_ts".into(),
        "make_zero".into(),
    ]);

    // HLS output（2 秒切片减少首片等待，移除多余 append_list 避免首片前输出 #EXT-X-DISCONTINUITY）
    let playlist_path = input.output_dir.join("index.m3u8");
    args.extend([
        "-f".into(),
        "hls".into(),
        "-hls_time".into(),
        "2".into(),
        "-hls_list_size".into(),
        "0".into(),
        "-hls_playlist_type".into(),
        "event".into(),
        "-hls_flags".into(),
        "independent_segments".into(),
    ]);

    if use_fmp4 {
        let seg_pattern = input.output_dir.join("seg_%05d.m4s");
        args.extend([
            "-hls_segment_type".into(),
            "fmp4".into(),
            "-hls_fmp4_init_filename".into(),
            "init.mp4".into(),
            "-hls_segment_filename".into(),
            seg_pattern.to_string_lossy().into_owned(),
        ]);
    } else {
        let seg_pattern = input.output_dir.join("seg_%05d.ts");
        args.extend([
            "-hls_segment_type".into(),
            "mpegts".into(),
            "-hls_segment_filename".into(),
            seg_pattern.to_string_lossy().into_owned(),
        ]);
    }

    args.push(playlist_path.to_string_lossy().into_owned());
    args
}

/// 构造提取或转换内封/外挂字幕为 WebVTT 的 FFmpeg 参数数组。
pub fn build_subtitle_vtt_args(
    source_url: &str,
    source_headers: &[(String, String)],
    stream_index: Option<i32>,
    output_vtt: &Path,
) -> Vec<String> {
    let mut args = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
    ];

    if (source_url.starts_with("http://") || source_url.starts_with("https://"))
        && !source_headers.is_empty()
    {
        let mut hdr_block = String::new();
        for (k, v) in source_headers {
            let clean_k = k.replace(['\r', '\n'], "");
            let clean_v = v.replace(['\r', '\n'], "");
            hdr_block.push_str(&format!("{clean_k}: {clean_v}\r\n"));
        }
        args.push("-headers".into());
        args.push(hdr_block);
    }

    args.push("-i".into());
    args.push(source_url.to_string());

    if let Some(idx) = stream_index {
        args.push("-map".into());
        args.push(format!("0:s:{idx}"));
    } else {
        args.push("-map".into());
        args.push("0:s:0".into());
    }

    args.extend([
        "-c:s".into(),
        "webvtt".into(),
        "-f".into(),
        "webvtt".into(),
        output_vtt.to_string_lossy().into_owned(),
    ]);
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn remux_h264_uses_video_copy_and_mpegts() {
        let target = TranscodeTargetConfig {
            mode: PlaybackMethod::Remux,
            video_codec: None,
            audio_codec: Some("aac".into()),
            max_height: None,
            video_bitrate_kbps: None,
            audio_stream_index: Some(1),
            subtitle_stream_index: None,
            burn_in_subtitle: false,
            start_time_secs: 0.0,
            preferred_acceleration: AccelerationMethod::None,
            allow_software_fallback: true,
        };
        let dir = PathBuf::from("/tmp/job1");
        let args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: "http://192.168.9.165:8077/emby/Videos/1/stream?static=true",
            source_headers: &[("X-Emby-Token".into(), "secret".into())],
            source_video_codec: Some("h264"),
            source_video_profile: Some("High"),
            source_video_bit_depth: Some(8),
            burn_in_subtitle_path: None,
            output_dir: &dir,
            target: &target,
            acceleration: AccelerationMethod::None,
            vaapi_device: None,
            vaapi_full_hwdecode: false,
        });
        assert!(args.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(args.windows(2).any(|w| w == ["-c:a", "aac"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["-af", "aresample=async=1:first_pts=0"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["-max_muxing_queue_size", "4096"]));
        assert!(args.windows(2).any(|w| w == ["-map", "0:a:1?"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["-hls_segment_type", "mpegts"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["-avoid_negative_ts", "make_zero"]));
        assert!(args
            .windows(2)
            .any(|w| w == ["-hls_flags", "independent_segments"]));
        assert!(!args.iter().any(|a| a == "h264_vaapi"));
    }

    #[test]
    fn remux_hevc_uses_fmp4_and_hvc1_tag() {
        let target = TranscodeTargetConfig {
            mode: PlaybackMethod::Remux,
            video_codec: None,
            audio_codec: None,
            max_height: None,
            video_bitrate_kbps: None,
            audio_stream_index: Some(1),
            subtitle_stream_index: None,
            burn_in_subtitle: false,
            start_time_secs: 0.0,
            preferred_acceleration: AccelerationMethod::None,
            allow_software_fallback: true,
        };
        let dir = PathBuf::from("/tmp/job2");
        let args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: "http://192.168.9.165:8077/video.mkv",
            source_headers: &[],
            source_video_codec: Some("hevc"),
            source_video_profile: Some("Main 10"),
            source_video_bit_depth: Some(10),
            burn_in_subtitle_path: None,
            output_dir: &dir,
            target: &target,
            acceleration: AccelerationMethod::None,
            vaapi_device: None,
            vaapi_full_hwdecode: false,
        });
        assert!(args.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(args.windows(2).any(|w| w == ["-tag:v", "hvc1"]));
        assert!(args.windows(2).any(|w| w == ["-hls_segment_type", "fmp4"]));
    }

    #[test]
    fn transcode_vaapi_sets_device_and_hwupload() {
        let target = TranscodeTargetConfig {
            mode: PlaybackMethod::Transcode,
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            max_height: Some(1080),
            video_bitrate_kbps: Some(8000),
            audio_stream_index: Some(1),
            subtitle_stream_index: None,
            burn_in_subtitle: false,
            start_time_secs: 30.0,
            preferred_acceleration: AccelerationMethod::Vaapi,
            allow_software_fallback: true,
        };
        let dir = PathBuf::from("/tmp/job3");
        // 全链路 VAAPI 硬解 + scale_vaapi
        let full_args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: "http://192.168.9.165:8077/video.mkv",
            source_headers: &[],
            source_video_codec: Some("hevc"),
            source_video_profile: Some("Main 10"),
            source_video_bit_depth: Some(10),
            burn_in_subtitle_path: None,
            output_dir: &dir,
            target: &target,
            acceleration: AccelerationMethod::Vaapi,
            vaapi_device: Some("/dev/dri/renderD128"),
            vaapi_full_hwdecode: true,
        });
        assert!(full_args.windows(2).any(|w| w == ["-hwaccel", "vaapi"]));
        assert!(full_args.iter().any(|a| a.contains("scale_vaapi=")));
        assert!(full_args.windows(2).any(|w| w == ["-c:v", "h264_vaapi"]));
        assert!(full_args.windows(2).any(|w| w == ["-ss", "30.000"]));

        // 混合 VAAPI 回退路径（CPU 解码 + hwupload）
        let hybrid_args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: "http://192.168.9.165:8077/video.mkv",
            source_headers: &[],
            source_video_codec: Some("hevc"),
            source_video_profile: None,
            source_video_bit_depth: None,
            burn_in_subtitle_path: None,
            output_dir: &dir,
            target: &target,
            acceleration: AccelerationMethod::Vaapi,
            vaapi_device: Some("/dev/dri/renderD128"),
            vaapi_full_hwdecode: false,
        });
        assert!(hybrid_args
            .windows(2)
            .any(|w| w == ["-vaapi_device", "/dev/dri/renderD128"]));
        assert!(hybrid_args.iter().any(|a| a.contains("hwupload")));
        assert!(hybrid_args.windows(2).any(|w| w == ["-rc_mode", "CQP"]));

        // H.264 High 4:4:4、老旧编码 rv40 与未知编码直接走混合 VAAPI，不触发无效全硬解
        for (vc, prof, bd) in [
            (Some("h264"), Some("High 4:4:4 Predictive"), Some(8)),
            (Some("h264"), Some("High 10"), Some(10)),
            (Some("rv40"), None, None),
            (Some("msmpeg4v3"), None, None),
            (Some("vc1"), None, None),
            (Some("av1"), None, None),
            (None, None, None),
        ] {
            let legacy_args = build_hls_ffmpeg_args(&FfmpegBuildInput {
                source_url: "http://192.168.9.165:8077/legacy.rm",
                source_headers: &[],
                source_video_codec: vc,
                source_video_profile: prof,
                source_video_bit_depth: bd,
                burn_in_subtitle_path: None,
                output_dir: &dir,
                target: &target,
                acceleration: AccelerationMethod::Vaapi,
                vaapi_device: Some("/dev/dri/renderD128"),
                vaapi_full_hwdecode: true,
            });
            assert!(
                !legacy_args.windows(2).any(|w| w == ["-hwaccel", "vaapi"]),
                "expected hybrid VAAPI for {vc:?}/{prof:?}/{bd:?}"
            );
            assert!(legacy_args.iter().any(|a| a.contains("hwupload")));
            assert!(legacy_args.windows(2).any(|w| w == ["-c:v", "h264_vaapi"]));
        }
    }

    #[test]
    fn burn_in_uses_libass_for_text_subs_and_overlay_for_bitmap_subs() {
        let dir = PathBuf::from("/tmp/job-sub");
        let sub_file = PathBuf::from("/app/cache/transcode/subtitles/abc123.vtt");

        // 1. 文本字幕烧录走 libass subtitles= 滤镜且关闭全硬解以便 CPU 叠字后再 hwupload
        let text_target = TranscodeTargetConfig {
            mode: PlaybackMethod::Transcode,
            video_codec: Some("h264".into()),
            audio_codec: Some("aac".into()),
            max_height: Some(1080),
            video_bitrate_kbps: Some(6000),
            audio_stream_index: Some(0),
            subtitle_stream_index: None,
            burn_in_subtitle: true,
            start_time_secs: 0.0,
            preferred_acceleration: AccelerationMethod::Vaapi,
            allow_software_fallback: true,
        };
        let text_args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: "http://smart-media-player:8080/api/v1/internal/sessions/1/raw",
            source_headers: &[],
            source_video_codec: Some("h264"),
            source_video_profile: Some("High"),
            source_video_bit_depth: Some(8),
            burn_in_subtitle_path: Some(&sub_file),
            output_dir: &dir,
            target: &text_target,
            acceleration: AccelerationMethod::Vaapi,
            vaapi_device: Some("/dev/dri/renderD128"),
            vaapi_full_hwdecode: true,
        });
        assert!(!text_args.windows(2).any(|w| w == ["-hwaccel", "vaapi"]));
        assert!(text_args
            .iter()
            .any(|a| a.contains("subtitles=filename=") && a.contains("abc123.vtt")));
        assert!(!text_args.iter().any(|a| a == "-filter_complex"));

        // 2. 图形字幕（PGS/VobSub）烧录走 [0:v:0][0:s:0]overlay
        let img_target = TranscodeTargetConfig {
            subtitle_stream_index: Some(0),
            ..text_target
        };
        let img_args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: "http://smart-media-player:8080/api/v1/internal/sessions/1/raw",
            source_headers: &[],
            source_video_codec: Some("h264"),
            source_video_profile: Some("High"),
            source_video_bit_depth: Some(8),
            burn_in_subtitle_path: None,
            output_dir: &dir,
            target: &img_target,
            acceleration: AccelerationMethod::Vaapi,
            vaapi_device: Some("/dev/dri/renderD128"),
            vaapi_full_hwdecode: true,
        });
        assert!(img_args.iter().any(|a| a.contains("[0:v:0][0:s:0]overlay")));
    }
}
