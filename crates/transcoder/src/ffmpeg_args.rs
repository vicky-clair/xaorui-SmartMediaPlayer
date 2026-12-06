//! 结构化 FFmpeg 命令行参数构造器。
//! 严禁拼接 Shell 字符串；按模式（Remux / VAAPI / QSV / NVENC / libx264）与字幕烧录需求安全构建参数数组。

use smp_core::{AccelerationMethod, PlaybackMethod, TranscodeTargetConfig};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct FfmpegBuildInput<'a> {
    pub source_url: &'a str,
    pub source_headers: &'a [(String, String)],
    pub source_video_codec: Option<&'a str>,
    pub output_dir: &'a Path,
    pub target: &'a TranscodeTargetConfig,
    pub acceleration: AccelerationMethod,
    pub vaapi_device: Option<&'a str>,
    /// 是否启用全链路 VAAPI 硬件解码 + `scale_vaapi` 核显缩放（不支持时自动回退混合模式）
    pub vaapi_full_hwdecode: bool,
}

fn codec_supports_vaapi_hwdecode(codec: Option<&str>) -> bool {
    matches!(
        codec.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("h264")
            | Some("avc")
            | Some("avc1")
            | Some("hevc")
            | Some("h265")
            | Some("hvc1")
            | Some("hev1")
            | Some("vp9")
            | Some("av1")
            | Some("mpeg2video")
            | Some("vc1")
            | None
    )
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
    let burn_image_sub = is_transcode
        && input.target.burn_in_subtitle
        && input.target.subtitle_stream_index.is_some();
    let use_full_vaapi = is_transcode
        && input.acceleration == AccelerationMethod::Vaapi
        && input.vaapi_full_hwdecode
        && !burn_image_sub
        && codec_supports_vaapi_hwdecode(input.source_video_codec);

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

    // 缩短远程流封装探测时间（1MB / 1s），并自动补全缺失 PTS，避免 FLV/MKV 拖拽起播时间戳异常
    args.extend([
        "-fflags".into(),
        "+genpts".into(),
        "-probesize".into(),
        "1M".into(),
        "-analyzeduration".into(),
        "1000000".into(),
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

    // Video encoding / copy
    let use_fmp4 = !is_transcode
        && matches!(
            input
                .source_video_codec
                .map(|s| s.to_ascii_lowercase())
                .as_deref(),
            Some("hevc") | Some("h265") | Some("hvc1") | Some("hev1") | Some("av1") | Some("vp9")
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
                Some("hevc") | Some("h265") | Some("hvc1") | Some("hev1")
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
            .map(|h| format!("scale=-2:'min(ih,{h})'"));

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
            args.extend([
                "-c:a".into(),
                "aac".into(),
                "-ac".into(),
                "2".into(),
                "-b:a".into(),
                "192k".into(),
                "-ar".into(),
                "48000".into(),
            ]);
        }
    }

    // Disable subtitle streams inside HLS segments (text subs delivered as WebVTT sidecar)
    args.push("-sn".into());

    // Machine-readable progress output on stdout
    args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into()]);

    // 防止 -ss 跳转后首包出现负 DTS/PTS，避免浏览器 MSE SourceBuffer 抛出 Shaka 3015 异常
    args.extend(["-avoid_negative_ts".into(), "make_zero".into()]);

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
            output_dir: &dir,
            target: &target,
            acceleration: AccelerationMethod::None,
            vaapi_device: None,
            vaapi_full_hwdecode: false,
        });
        assert!(args.windows(2).any(|w| w == ["-c:v", "copy"]));
        assert!(args.windows(2).any(|w| w == ["-c:a", "aac"]));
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
    }
}
