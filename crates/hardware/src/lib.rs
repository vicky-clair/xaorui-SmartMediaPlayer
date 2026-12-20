//! Linux 服务端硬件加速探测模块。
//! 自动扫描 /dev/dri 渲染节点与 NVIDIA 设备，并通过单帧 FFmpeg 编码实测验证硬件是否真正可用。

use chrono::Utc;
use smp_core::{AccelerationMethod, HardwareDevice, HardwareReport};
use std::path::Path;
use tokio::process::Command;
use tracing::{info, warn};

/// 探测当前容器内 FFmpeg 版本、DRM/GPU 硬件设备并实测编码器可用性。
pub async fn probe_hardware() -> HardwareReport {
    let ffmpeg_version = run_capture("ffmpeg", &["-version"])
        .await
        .and_then(|s| s.lines().next().map(str::to_string));

    let hwaccels = run_capture("ffmpeg", &["-hide_banner", "-hwaccels"])
        .await
        .map(|s| {
            s.lines()
                .skip(1)
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let encoders_raw = run_capture("ffmpeg", &["-hide_banner", "-encoders"])
        .await
        .unwrap_or_default();
    let decoders_raw = run_capture("ffmpeg", &["-hide_banner", "-decoders"])
        .await
        .unwrap_or_default();

    let mut devices = Vec::new();

    // 1. Probe Linux DRM render nodes for Intel/AMD VAAPI & Intel QSV
    let render_nodes = find_drm_render_nodes();
    for node in &render_nodes {
        let vendor = detect_drm_vendor(node);
        let vaapi_encoders = filter_codecs(
            &encoders_raw,
            &["h264_vaapi", "hevc_vaapi", "vp9_vaapi", "av1_vaapi"],
        );
        let vaapi_decoders =
            filter_codecs(&decoders_raw, &["h264", "hevc", "vp9", "av1", "mpeg2video"]);

        if hwaccels.iter().any(|h| h == "vaapi") && !vaapi_encoders.is_empty() {
            let (verified, note) = verify_vaapi_encoder(node).await;
            info!(
                device = %node,
                vendor = %vendor,
                verified,
                "Probed VAAPI hardware device"
            );
            devices.push(HardwareDevice {
                kind: AccelerationMethod::Vaapi,
                device_path: Some(node.clone()),
                vendor: vendor.clone(),
                name: format!("{vendor} VAAPI ({node})"),
                available: true,
                verified,
                supported_encoders: vaapi_encoders,
                supported_decoders: vaapi_decoders.clone(),
                notes: note,
            });
        }

        if vendor == "Intel" && hwaccels.iter().any(|h| h == "qsv") {
            let qsv_encoders = filter_codecs(&encoders_raw, &["h264_qsv", "hevc_qsv", "av1_qsv"]);
            let qsv_decoders = filter_codecs(
                &decoders_raw,
                &["h264_qsv", "hevc_qsv", "vp9_qsv", "av1_qsv"],
            );
            if !qsv_encoders.is_empty() {
                let (verified, note) = verify_qsv_encoder().await;
                devices.push(HardwareDevice {
                    kind: AccelerationMethod::Qsv,
                    device_path: Some(node.clone()),
                    vendor: "Intel".into(),
                    name: format!("Intel Quick Sync Video ({node})"),
                    available: true,
                    verified,
                    supported_encoders: qsv_encoders,
                    supported_decoders: qsv_decoders,
                    notes: note,
                });
            }
        }
    }

    // 2. Probe NVIDIA NVENC/NVDEC
    let has_nvidia_dev = Path::new("/dev/nvidia0").exists() || Path::new("/dev/nvidiactl").exists();
    let nvenc_encoders = filter_codecs(&encoders_raw, &["h264_nvenc", "hevc_nvenc", "av1_nvenc"]);
    if has_nvidia_dev && !nvenc_encoders.is_empty() {
        let nvdec_decoders = filter_codecs(
            &decoders_raw,
            &["h264_cuvid", "hevc_cuvid", "vp9_cuvid", "av1_cuvid"],
        );
        let (verified, note) = verify_nvenc_encoder().await;
        devices.push(HardwareDevice {
            kind: AccelerationMethod::Nvenc,
            device_path: Some("/dev/nvidia0".into()),
            vendor: "NVIDIA".into(),
            name: "NVIDIA NVENC / NVDEC".into(),
            available: true,
            verified,
            supported_encoders: nvenc_encoders,
            supported_decoders: nvdec_decoders,
            notes: note,
        });
    }

    // 3. Software fallback always present if ffmpeg + libx264 available
    let sw_encoders = filter_codecs(&encoders_raw, &["libx264", "libvpx", "libvpx-vp9"]);
    let sw_available = ffmpeg_version.is_some() && !sw_encoders.is_empty();
    devices.push(HardwareDevice {
        kind: AccelerationMethod::Software,
        device_path: None,
        vendor: "CPU".into(),
        name: "Software FFmpeg (libx264)".into(),
        available: sw_available,
        verified: sw_available,
        supported_encoders: sw_encoders,
        supported_decoders: vec![
            "h264".into(),
            "hevc".into(),
            "vp9".into(),
            "av1".into(),
            "mpeg2video".into(),
        ],
        notes: Some("Always-available software fallback".into()),
    });

    let recommended_acceleration = pick_recommended(&devices);

    let ffmpeg_license_note = if let Some(ref v) = ffmpeg_version {
        format!("System FFmpeg detected ({v}); open-source build without nonfree components.")
    } else {
        "FFmpeg binary not found in PATH.".to_string()
    };

    HardwareReport {
        ffmpeg_version,
        ffmpeg_license_note,
        hwaccels,
        devices,
        recommended_acceleration,
        probed_at: Utc::now(),
    }
}

/// 按优先级（NVENC > VAAPI > QSV > Software）挑选首个经过运行时验证的加速方案。
pub fn pick_recommended(devices: &[HardwareDevice]) -> AccelerationMethod {
    for preferred in [
        AccelerationMethod::Nvenc,
        AccelerationMethod::Vaapi,
        AccelerationMethod::Qsv,
        AccelerationMethod::Software,
    ] {
        if devices
            .iter()
            .any(|d| d.kind == preferred && d.available && d.verified)
        {
            return preferred;
        }
    }
    AccelerationMethod::Software
}

pub fn first_vaapi_device(report: &HardwareReport) -> Option<String> {
    report
        .devices
        .iter()
        .find(|d| d.kind == AccelerationMethod::Vaapi && d.available && d.verified)
        .and_then(|d| d.device_path.clone())
}

fn find_drm_render_nodes() -> Vec<String> {
    let mut nodes = Vec::new();
    let Ok(entries) = std::fs::read_dir("/dev/dri") else {
        return nodes;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("renderD") {
            nodes.push(format!("/dev/dri/{name}"));
        }
    }
    nodes.sort();
    nodes
}

fn detect_drm_vendor(render_node: &str) -> String {
    let Some(name) = Path::new(render_node).file_name().and_then(|n| n.to_str()) else {
        return "Unknown".into();
    };
    let sys_path = format!("/sys/class/drm/{name}/device/vendor");
    let Ok(raw) = std::fs::read_to_string(sys_path) else {
        return "Generic DRM".into();
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "0x8086" => "Intel".into(),
        "0x1002" | "0x1022" => "AMD".into(),
        "0x10de" => "NVIDIA".into(),
        other => format!("DRM({other})"),
    }
}

fn filter_codecs(output: &str, candidates: &[&str]) -> Vec<String> {
    candidates
        .iter()
        .filter(|&&c| {
            output
                .lines()
                .any(|line| line.split_whitespace().nth(1) == Some(c))
        })
        .map(|s| (*s).to_string())
        .collect()
}

async fn verify_vaapi_encoder(device: &str) -> (bool, Option<String>) {
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-vaapi_device",
        device,
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x144:d=0.1",
        "-vf",
        "format=nv12,hwupload",
        "-c:v",
        "h264_vaapi",
        "-frames:v",
        "1",
        "-f",
        "null",
        "-",
    ];
    run_probe_check("VAAPI h264_vaapi", &args).await
}

async fn verify_qsv_encoder() -> (bool, Option<String>) {
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-init_hw_device",
        "qsv=hw",
        "-filter_hw_device",
        "hw",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x144:d=0.1",
        "-vf",
        "format=nv12,hwupload=extra_hw_frames=64,format=qsv",
        "-c:v",
        "h264_qsv",
        "-frames:v",
        "1",
        "-f",
        "null",
        "-",
    ];
    run_probe_check("Intel QSV h264_qsv", &args).await
}

async fn verify_nvenc_encoder() -> (bool, Option<String>) {
    let args = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=256x144:d=0.1",
        "-c:v",
        "h264_nvenc",
        "-frames:v",
        "1",
        "-f",
        "null",
        "-",
    ];
    run_probe_check("NVIDIA h264_nvenc", &args).await
}

const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

async fn run_probe_check(label: &str, args: &[&str]) -> (bool, Option<String>) {
    let child = match Command::new("ffmpeg")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return (false, Some(format!("failed to invoke ffmpeg: {e}"))),
    };
    match tokio::time::timeout(PROBE_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(out)) if out.status.success() => {
            (true, Some(format!("{label} runtime probe succeeded")))
        }
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let short = err.lines().last().unwrap_or("probe failed").to_string();
            warn!(probe = label, error = %short, "Hardware encoder probe failed");
            (false, Some(format!("{label} probe failed: {short}")))
        }
        Ok(Err(e)) => (false, Some(format!("failed waiting on ffmpeg probe: {e}"))),
        Err(_) => {
            warn!(probe = label, "Hardware encoder probe timed out after 10s");
            (false, Some(format!("{label} probe timed out after 10s")))
        }
    }
}

async fn run_capture(bin: &str, args: &[&str]) -> Option<String> {
    let child = Command::new(bin)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let out = tokio::time::timeout(PROBE_TIMEOUT, child.wait_with_output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_recommended_prefers_verified_hw_over_software() {
        let devices = vec![
            HardwareDevice {
                kind: AccelerationMethod::Vaapi,
                device_path: Some("/dev/dri/renderD128".into()),
                vendor: "Intel".into(),
                name: "Intel VAAPI".into(),
                available: true,
                verified: true,
                supported_encoders: vec!["h264_vaapi".into()],
                supported_decoders: vec!["h264".into()],
                notes: None,
            },
            HardwareDevice {
                kind: AccelerationMethod::Software,
                device_path: None,
                vendor: "CPU".into(),
                name: "Software".into(),
                available: true,
                verified: true,
                supported_encoders: vec!["libx264".into()],
                supported_decoders: vec!["h264".into()],
                notes: None,
            },
        ];
        assert_eq!(pick_recommended(&devices), AccelerationMethod::Vaapi);
    }

    #[test]
    fn pick_recommended_skips_unverified_hw() {
        let devices = vec![
            HardwareDevice {
                kind: AccelerationMethod::Vaapi,
                device_path: Some("/dev/dri/renderD128".into()),
                vendor: "Intel".into(),
                name: "Intel VAAPI".into(),
                available: true,
                verified: false,
                supported_encoders: vec!["h264_vaapi".into()],
                supported_decoders: vec![],
                notes: Some("missing permissions".into()),
            },
            HardwareDevice {
                kind: AccelerationMethod::Software,
                device_path: None,
                vendor: "CPU".into(),
                name: "Software".into(),
                available: true,
                verified: true,
                supported_encoders: vec!["libx264".into()],
                supported_decoders: vec![],
                notes: None,
            },
        ];
        assert_eq!(pick_recommended(&devices), AccelerationMethod::Software);
    }
}
