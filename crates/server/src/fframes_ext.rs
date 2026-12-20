//! 可选 fframes 影院片头与同步校准扩展集成层（遵守 AGENTS.md 第 15 节隔离策略）。
//! 该模块完全独立，未安装 fframes 时不会影响核心直通、封装、转码或 Emby/Jellyfin/Plex 播放。

use serde::{Deserialize, Serialize};
use smp_core::{AppError, AppResult};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::Semaphore;
use tracing::{info, warn};
use uuid::Uuid;

/// Optional fframes video-generation extension (AGENTS.md Section 15).
/// Never required for Direct Play, Remux, standard FFmpeg transcoding, Emby, or Plex.
#[derive(Clone)]
pub struct FframesExtension {
    binary_path: Option<PathBuf>,
    media_dir: Option<PathBuf>,
    clips_dir: PathBuf,
    /// 限制 fframes-studio 渲染并发为 1，防止并发进程打满主机 CPU（GFR-009）
    render_semaphore: Arc<Semaphore>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FframesClipInfo {
    pub filename: String,
    pub preset: String,
    pub title: String,
    pub subtitle: String,
    pub duration_secs: f64,
    pub size_bytes: u64,
    pub playback_url: String,
    pub download_url: String,
    pub poster_url: Option<String>,
    pub subtitle_url: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FframesStatus {
    pub available: bool,
    pub policy_note: String,
    pub clips: Vec<FframesClipInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FframesRenderRequest {
    #[serde(default = "default_preset")]
    pub preset: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub draft: bool,
}

fn default_preset() -> String {
    "cinema-intro".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ClipMeta {
    preset: String,
    title: String,
    subtitle: String,
    duration_secs: f64,
    created_at: String,
}

impl FframesExtension {
    pub fn new(
        binary_path: Option<PathBuf>,
        media_dir: Option<PathBuf>,
        clips_dir: PathBuf,
    ) -> Self {
        let resolved_bin = binary_path.filter(|p| p.exists());
        let resolved_media = media_dir.filter(|p| p.exists());
        Self {
            binary_path: resolved_bin,
            media_dir: resolved_media,
            clips_dir,
            render_semaphore: Arc::new(Semaphore::new(1)),
        }
    }

    /// 启动期清扫 `_uploads/` 下因上次断连/异常退出遗留的临时上传残片（GFR-009）。
    pub async fn sweep_stale_uploads(&self) {
        let uploads_dir = self.clips_dir.join("_uploads");
        let Ok(mut rd) = tokio::fs::read_dir(&uploads_dir).await else {
            return;
        };
        let mut removed = 0usize;
        while let Ok(Some(ent)) = rd.next_entry().await {
            let p = ent.path();
            if p.is_file() && tokio::fs::remove_file(&p).await.is_ok() {
                removed += 1;
            }
        }
        if removed > 0 {
            info!(
                removed_files = removed,
                "Swept stale studio upload files on startup"
            );
        }
    }

    pub async fn status(&self) -> FframesStatus {
        let mut clips = Vec::new();
        if let Ok(mut entries) = tokio::fs::read_dir(&self.clips_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("mp4") {
                    continue;
                }
                let Ok(meta) = entry.metadata().await else {
                    continue;
                };
                let filename = entry.file_name().to_string_lossy().to_string();
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("clip")
                    .to_string();

                let sidecar_meta: Option<ClipMeta> =
                    tokio::fs::read_to_string(self.clips_dir.join(format!("{stem}.json")))
                        .await
                        .ok()
                        .and_then(|s| serde_json::from_str(&s).ok());

                let (preset, title, subtitle, duration_secs, created_at) = match sidecar_meta {
                    Some(m) => (m.preset, m.title, m.subtitle, m.duration_secs, m.created_at),
                    None => {
                        let is_sync = filename.contains("av-sync");
                        (
                            if is_sync { "av-sync" } else { "cinema-intro" }.to_string(),
                            if is_sync {
                                "音画与字幕同步校准测试片".to_string()
                            } else {
                                stem.clone()
                            },
                            if is_sync {
                                "1kHz 整秒滴声 · 逐帧游标 · WebVTT 同步字幕".to_string()
                            } else {
                                "fframes 影院片头动画".to_string()
                            },
                            if is_sync { 10.0 } else { 6.0 },
                            chrono::Utc::now().to_rfc3339(),
                        )
                    }
                };

                let poster_name = format!("{stem}.png");
                let poster_url = if self.clips_dir.join(&poster_name).exists() {
                    Some(format!("/api/v1/extensions/fframes/assets/{poster_name}"))
                } else {
                    None
                };

                let vtt_name = format!("{stem}.vtt");
                let subtitle_url = if self.clips_dir.join(&vtt_name).exists() {
                    Some(format!("/api/v1/extensions/fframes/assets/{vtt_name}"))
                } else {
                    None
                };

                clips.push(FframesClipInfo {
                    playback_url: format!("/api/v1/extensions/fframes/clips/{filename}"),
                    download_url: format!("/api/v1/extensions/fframes/clips/{filename}?download=1"),
                    filename,
                    preset,
                    title,
                    subtitle,
                    duration_secs,
                    size_bytes: meta.len(),
                    poster_url,
                    subtitle_url,
                    created_at,
                });
            }
        }
        clips.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        FframesStatus {
            available: self.binary_path.is_some(),
            policy_note: "Optional fframes studio extension (isolated per AGENTS.md Section 15). Core Direct Play, Remux, FFmpeg transcoding, and Emby/Plex run independently.".into(),
            clips,
        }
    }

    pub async fn render_clip(&self, req: FframesRenderRequest) -> AppResult<FframesClipInfo> {
        let Some(ref bin) = self.binary_path else {
            return Err(AppError::NotFound(
                "optional fframes-studio binary is not installed in this container".into(),
            ));
        };

        let preset = match req.preset.as_str() {
            "cinema-intro" | "av-sync" => req.preset.as_str(),
            other => {
                return Err(AppError::BadRequest(format!(
                    "unsupported fframes preset '{other}'; expected 'cinema-intro' or 'av-sync'"
                )))
            }
        };

        let clean_title = req.title.trim();
        if clean_title.is_empty() || clean_title.chars().count() > 60 {
            return Err(AppError::BadRequest(
                "title must be between 1 and 60 characters".into(),
            ));
        }

        let clean_subtitle = if req.subtitle.trim().is_empty() {
            if preset == "av-sync" {
                "1kHz 整秒滴声 · 逐帧游标 · WebVTT 同步字幕".to_string()
            } else {
                "4K HDR  ·  Direct Play  ·  Intel VAAPI".to_string()
            }
        } else {
            req.subtitle.trim().chars().take(80).collect()
        };

        // 限制工坊模板渲染并发为 1，并使用 UUID 防同秒文件名碰撞（GFR-009）
        let _render_permit = self
            .render_semaphore
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                AppError::Conflict("another fframes studio render is already running".into())
            })?;

        tokio::fs::create_dir_all(&self.clips_dir)
            .await
            .map_err(|e| AppError::Internal(format!("failed creating fframes clips dir: {e}")))?;

        let ts = chrono::Utc::now().timestamp();
        let short_id = &Uuid::new_v4().simple().to_string()[..6];
        let stem = format!("{preset}-{ts}-{short_id}");
        let filename = format!("{stem}.mp4");
        let out_path = self.clips_dir.join(&filename);
        let poster_dir = self
            .clips_dir
            .join(format!("tmp-poster-{}", Uuid::new_v4().simple()));

        let mut base_flags: Vec<String> = vec![
            "--preset".into(),
            preset.into(),
            "--title".into(),
            clean_title.into(),
            "--subtitle".into(),
            clean_subtitle.clone(),
        ];
        if let Some(ref mdir) = self.media_dir {
            base_flags.push("--media-dir".into());
            base_flags.push(mdir.to_string_lossy().into_owned());
        }

        // 1. Render MP4 video with fframes-studio (with kill_on_drop + explicit 180s timeout)
        let mut render_args = base_flags.clone();
        render_args.extend([
            "render".into(),
            "-o".into(),
            out_path.to_string_lossy().into_owned(),
        ]);
        if req.draft {
            render_args.push("--draft".into());
        }

        info!(preset = preset, output = %filename, "Rendering fframes studio clip");
        let child = Command::new(bin)
            .args(&render_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| AppError::Internal(format!("failed running fframes-studio: {e}")))?;
        let output = tokio::time::timeout(Duration::from_secs(180), child.wait_with_output())
            .await
            .map_err(|_| AppError::Internal("fframes render timed out".into()))?
            .map_err(|e| AppError::Internal(format!("fframes render wait failed: {e}")))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(AppError::Internal(format!(
                "fframes render failed: {}",
                err.lines().last().unwrap_or("unknown error")
            )));
        }

        // 2. Render crisp 16:9 poster thumbnail PNG via `fframes-studio frame`
        let poster_time = if preset == "av-sync" { "1.0s" } else { "1.8s" };
        let mut frame_args = base_flags;
        frame_args.extend([
            "frame".into(),
            poster_time.into(),
            "--scale".into(),
            "0.5".into(),
            "-o".into(),
            poster_dir.to_string_lossy().into_owned(),
        ]);
        let mut poster_url = None;
        if let Ok(fr_child) = Command::new(bin)
            .args(&frame_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            if let Ok(Ok(fr_out)) =
                tokio::time::timeout(Duration::from_secs(45), fr_child.wait_with_output()).await
            {
                if fr_out.status.success() {
                    if let Ok(mut rd) = tokio::fs::read_dir(&poster_dir).await {
                        while let Ok(Some(ent)) = rd.next_entry().await {
                            if ent.path().extension().and_then(|e| e.to_str()) == Some("png") {
                                let dest = self.clips_dir.join(format!("{stem}.png"));
                                if tokio::fs::rename(ent.path(), &dest).await.is_ok() {
                                    poster_url = Some(format!(
                                        "/api/v1/extensions/fframes/assets/{stem}.png"
                                    ));
                                }
                                break;
                            }
                        }
                    }
                } else {
                    warn!("fframes poster frame generation skipped");
                }
            }
        }
        let _ = tokio::fs::remove_dir_all(&poster_dir).await;

        // 3. For av-sync preset, write frame-accurate calibration WebVTT subtitle track
        let mut subtitle_url = None;
        if preset == "av-sync" {
            let vtt_path = self.clips_dir.join(format!("{stem}.vtt"));
            if tokio::fs::write(&vtt_path, build_av_sync_vtt())
                .await
                .is_ok()
            {
                subtitle_url = Some(format!("/api/v1/extensions/fframes/assets/{stem}.vtt"));
            }
        }

        // 4. Write sidecar metadata JSON
        let duration_secs = if preset == "av-sync" { 10.0 } else { 6.0 };
        let created_at = chrono::Utc::now().to_rfc3339();
        let meta_obj = ClipMeta {
            preset: preset.to_string(),
            title: clean_title.to_string(),
            subtitle: clean_subtitle.clone(),
            duration_secs,
            created_at: created_at.clone(),
        };
        if let Ok(meta_json) = serde_json::to_string_pretty(&meta_obj) {
            let _ = tokio::fs::write(self.clips_dir.join(format!("{stem}.json")), meta_json).await;
        }

        let fmeta = tokio::fs::metadata(&out_path)
            .await
            .map_err(|e| AppError::Internal(format!("rendered clip missing: {e}")))?;

        Ok(FframesClipInfo {
            playback_url: format!("/api/v1/extensions/fframes/clips/{filename}"),
            download_url: format!("/api/v1/extensions/fframes/clips/{filename}?download=1"),
            filename,
            preset: preset.to_string(),
            title: clean_title.to_string(),
            subtitle: clean_subtitle,
            duration_secs,
            size_bytes: fmeta.len(),
            poster_url,
            subtitle_url,
            created_at,
        })
    }

    pub fn clips_dir(&self) -> &Path {
        &self.clips_dir
    }

    pub fn is_available(&self) -> bool {
        self.binary_path.is_some()
    }

    /// 渲染一个临时 6 秒影院片头至指定路径，供上传短视频前置拼接使用。
    pub async fn render_temp_intro(
        &self,
        out_path: &Path,
        title: &str,
        subtitle: &str,
    ) -> AppResult<()> {
        let Some(ref bin) = self.binary_path else {
            return Err(AppError::NotFound(
                "fframes-studio binary is not installed; disable prepend_intro to render directly"
                    .into(),
            ));
        };
        // 与 render_clip 共享单并发信号量，防止并发片头渲染耗尽 CPU（CQR-010）
        let _permit = self
            .render_semaphore
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                AppError::Conflict(
                    "another fframes render job is already in progress; please wait".into(),
                )
            })?;
        let clean_title: String = title.chars().take(60).collect();
        let clean_subtitle: String = subtitle.chars().take(80).collect();
        let mut args: Vec<String> = vec![
            "--preset=cinema-intro".into(),
            format!("--title={clean_title}"),
            format!("--subtitle={clean_subtitle}"),
        ];
        if let Some(ref mdir) = self.media_dir {
            args.push("--media-dir".into());
            args.push(mdir.to_string_lossy().into_owned());
        }
        args.extend([
            "render".into(),
            "-o".into(),
            out_path.to_string_lossy().into_owned(),
        ]);

        let child = Command::new(bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| AppError::Internal(format!("failed running fframes-studio: {e}")))?;
        let output = tokio::time::timeout(Duration::from_secs(120), child.wait_with_output())
            .await
            .map_err(|_| AppError::Internal("fframes intro render timed out".into()))?
            .map_err(|e| AppError::Internal(format!("fframes intro render wait failed: {e}")))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(AppError::Internal(format!(
                "fframes intro render failed: {}",
                err.lines().last().unwrap_or("unknown error")
            )));
        }
        Ok(())
    }

    /// 为用户上传并渲染完成的短视频写入 sidecar JSON 并返回统一 `FframesClipInfo`。
    pub async fn register_uploaded_clip(
        &self,
        stem: &str,
        title: String,
        subtitle: String,
        duration_secs: f64,
        size_bytes: u64,
        has_poster: bool,
    ) -> FframesClipInfo {
        let filename = format!("{stem}.mp4");
        let created_at = chrono::Utc::now().to_rfc3339();
        let meta_obj = ClipMeta {
            preset: "upload".to_string(),
            title: title.clone(),
            subtitle: subtitle.clone(),
            duration_secs,
            created_at: created_at.clone(),
        };
        if let Ok(meta_json) = serde_json::to_string_pretty(&meta_obj) {
            let _ = tokio::fs::write(self.clips_dir.join(format!("{stem}.json")), meta_json).await;
        }
        let poster_url = if has_poster {
            Some(format!("/api/v1/extensions/fframes/assets/{stem}.png"))
        } else {
            None
        };
        FframesClipInfo {
            playback_url: format!("/api/v1/extensions/fframes/clips/{filename}"),
            download_url: format!("/api/v1/extensions/fframes/clips/{filename}?download=1"),
            filename,
            preset: "upload".to_string(),
            title,
            subtitle,
            duration_secs,
            size_bytes,
            poster_url,
            subtitle_url: None,
            created_at,
        }
    }

    pub async fn delete_clip(&self, filename: &str) -> AppResult<()> {
        let path = self.resolve_clip(filename)?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let _ = tokio::fs::remove_file(&path).await;
        if !stem.is_empty() {
            for ext in ["json", "png", "vtt"] {
                let _ = tokio::fs::remove_file(self.clips_dir.join(format!("{stem}.{ext}"))).await;
            }
        }
        Ok(())
    }

    pub fn resolve_clip(&self, filename: &str) -> AppResult<PathBuf> {
        validate_safe_filename(filename, &["mp4"])?;
        let path = self.clips_dir.join(filename);
        if !path.exists() {
            return Err(AppError::NotFound("clip not found".into()));
        }
        Ok(path)
    }

    pub fn resolve_asset(&self, filename: &str) -> AppResult<PathBuf> {
        validate_safe_filename(filename, &["png", "jpg", "vtt"])?;
        let path = self.clips_dir.join(filename);
        if !path.exists() {
            return Err(AppError::NotFound("asset not found".into()));
        }
        Ok(path)
    }
}

fn validate_safe_filename(filename: &str, allowed_exts: &[&str]) -> AppResult<()> {
    if filename.is_empty()
        || filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
        || !filename
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(AppError::SecurityViolation("invalid filename".into()));
    }
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    if !allowed_exts.contains(&ext) {
        return Err(AppError::SecurityViolation(
            "unsupported asset extension".into(),
        ));
    }
    Ok(())
}

pub fn build_av_sync_vtt() -> String {
    let mut vtt = String::from("WEBVTT\n\n");
    for beat in 1..=9 {
        let tone = if beat == 5 {
            "1.5kHz 中点基准音"
        } else {
            "1kHz 校准滴声"
        };
        vtt.push_str(&format!(
            "00:00:{beat:02}.000 --> 00:00:{beat:02}.420\n● 同步点 #{beat} ({beat}.0s) · {tone}\n如字幕早/晚于整秒闪光，请用右下角字幕偏移 ±0.25s 微调\n\n"
        ));
    }
    vtt
}
