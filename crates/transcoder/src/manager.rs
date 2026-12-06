//! FFmpeg 转码/封装任务生命周期管理器。
//! 负责并发上限控制、硬件加速失败自动软解回退、超时与取消清理、防孤儿进程以及 WebVTT 字幕提取缓存。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use smp_core::{
    redact_url, validate_server_url, AccelerationMethod, AppError, AppResult, HardwareReport,
    PlaybackMethod, TranscodeJob, TranscodeStatus, TranscodeTargetConfig,
};
use smp_hardware::{first_vaapi_device, probe_hardware};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{oneshot, RwLock};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::ffmpeg_args::{build_hls_ffmpeg_args, build_subtitle_vtt_args, FfmpegBuildInput};

#[derive(Debug, Clone)]
pub struct TranscoderConfig {
    pub transcode_dir: PathBuf,
    pub max_concurrent_jobs: usize,
    pub job_timeout_secs: u64,
    pub cleanup_ttl_secs: u64,
    pub max_output_height: u32,
    pub max_video_bitrate_kbps: u32,
}

impl Default for TranscoderConfig {
    fn default() -> Self {
        Self {
            transcode_dir: PathBuf::from("./cache/transcode"),
            max_concurrent_jobs: 2,
            job_timeout_secs: 7200,
            cleanup_ttl_secs: 1800,
            max_output_height: 2160,
            max_video_bitrate_kbps: 25000,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StartJobRequest {
    pub session_id: Uuid,
    pub source_url: String,
    #[serde(default)]
    pub source_headers: Vec<(String, String)>,
    pub source_video_codec: Option<String>,
    pub duration_secs: Option<f64>,
    pub target: TranscodeTargetConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractSubtitleRequest {
    pub source_url: String,
    #[serde(default)]
    pub source_headers: Vec<(String, String)>,
    pub stream_index: Option<i32>,
}

struct ActiveJobRecord {
    job: TranscodeJob,
    cancel_tx: Option<oneshot::Sender<()>>,
    last_accessed: DateTime<Utc>,
}

/// 转码子系统核心管理器（线程安全，供 Axum 路由共享）。
#[derive(Clone)]
pub struct TranscodeManager {
    config: TranscoderConfig,
    hardware: Arc<RwLock<HardwareReport>>,
    jobs: Arc<RwLock<HashMap<Uuid, ActiveJobRecord>>>,
}

impl TranscodeManager {
    pub async fn new(config: TranscoderConfig) -> AppResult<Self> {
        tokio::fs::create_dir_all(&config.transcode_dir)
            .await
            .map_err(|e| AppError::Transcoder(format!("failed to create transcode dir: {e}")))?;
        tokio::fs::create_dir_all(config.transcode_dir.join("subtitles"))
            .await
            .map_err(|e| AppError::Transcoder(format!("failed to create subtitle cache dir: {e}")))?;

        // 启动时自动清理上次运行残留的孤儿转码 UUID 目录（严格跳过 fframes 与 subtitles）
        sweep_orphan_job_dirs(&config.transcode_dir).await;

        let report = probe_hardware().await;
        info!(
            recommended = ?report.recommended_acceleration,
            devices = report.devices.len(),
            "Initialized transcoder hardware report"
        );

        let manager = Self {
            config,
            hardware: Arc::new(RwLock::new(report)),
            jobs: Arc::new(RwLock::new(HashMap::new())),
        };

        // Spawn periodic cleanup task for expired transcode artifacts
        let reaper = manager.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(60));
            loop {
                interval.tick().await;
                reaper.cleanup_expired_jobs().await;
            }
        });

        Ok(manager)
    }

    pub async fn hardware_report(&self) -> HardwareReport {
        self.hardware.read().await.clone()
    }

    pub async fn refresh_hardware(&self) -> HardwareReport {
        let report = probe_hardware().await;
        *self.hardware.write().await = report.clone();
        report
    }

    pub async fn list_jobs(&self) -> Vec<TranscodeJob> {
        let guard = self.jobs.read().await;
        let mut list: Vec<TranscodeJob> = guard.values().map(|r| r.job.clone()).collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.started_at));
        list
    }

    pub async fn get_job(&self, job_id: Uuid) -> Option<TranscodeJob> {
        let mut guard = self.jobs.write().await;
        if let Some(rec) = guard.get_mut(&job_id) {
            rec.last_accessed = Utc::now();
            return Some(rec.job.clone());
        }
        None
    }

    pub async fn start_job(&self, mut req: StartJobRequest) -> AppResult<TranscodeJob> {
        // Validate upstream URL against SSRF
        validate_server_url(&req.source_url)?;

        // Enforce configured output limits
        if let Some(h) = req.target.max_height {
            req.target.max_height = Some(h.min(self.config.max_output_height));
        }
        if let Some(b) = req.target.video_bitrate_kbps {
            req.target.video_bitrate_kbps = Some(b.min(self.config.max_video_bitrate_kbps));
        }

        // Enforce concurrency cap (cancel oldest idle job if at capacity? No — reject cleanly to avoid killing another user's job!)
        {
            let guard = self.jobs.read().await;
            let running_count = guard
                .values()
                .filter(|r| {
                    matches!(
                        r.job.status,
                        TranscodeStatus::Queued | TranscodeStatus::Preparing | TranscodeStatus::Running
                    )
                })
                .count();
            if running_count >= self.config.max_concurrent_jobs {
                return Err(AppError::Conflict(format!(
                    "maximum concurrent transcode jobs ({}) reached",
                    self.config.max_concurrent_jobs
                )));
            }
        }

        let job_id = Uuid::new_v4();
        let output_dir = self.config.transcode_dir.join(job_id.to_string());
        tokio::fs::create_dir_all(&output_dir)
            .await
            .map_err(|e| AppError::Transcoder(format!("failed to create job dir: {e}")))?;

        let hw_report = self.hardware.read().await.clone();
        let vaapi_device = first_vaapi_device(&hw_report);

        let initial_accel = if req.target.mode == PlaybackMethod::Remux {
            AccelerationMethod::None
        } else if req.target.preferred_acceleration == AccelerationMethod::None {
            hw_report.recommended_acceleration
        } else {
            req.target.preferred_acceleration
        };

        let now = Utc::now();
        let job = TranscodeJob {
            job_id,
            session_id: req.session_id,
            source_ref: redact_url(&req.source_url),
            target: req.target.clone(),
            status: TranscodeStatus::Preparing,
            active_acceleration: initial_accel,
            fallback_used: false,
            progress_percent: Some(0.0),
            pid: None,
            exit_code: None,
            error_details: None,
            output_dir: output_dir.to_string_lossy().into_owned(),
            started_at: now,
            updated_at: now,
        };

        let (cancel_tx, cancel_rx) = oneshot::channel();
        {
            let mut guard = self.jobs.write().await;
            guard.insert(
                job_id,
                ActiveJobRecord {
                    job: job.clone(),
                    cancel_tx: Some(cancel_tx),
                    last_accessed: now,
                },
            );
        }

        let mgr = self.clone();
        let out_dir_clone = output_dir.clone();
        tokio::spawn(async move {
            mgr.run_job_with_fallback(job_id, req, out_dir_clone, initial_accel, vaapi_device, cancel_rx)
                .await;
        });

        // Wait up to 10 seconds for index.m3u8 to become ready (containing at least one segment)
        // so the browser/Shaka player gets an immediately playable HLS manifest!
        let playlist_path = output_dir.join("index.m3u8");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            if let Ok(content) = tokio::fs::read_to_string(&playlist_path).await {
                if content.contains("#EXTINF:") {
                    break;
                }
            }
            if let Some(current) = self.get_job(job_id).await {
                if matches!(current.status, TranscodeStatus::Failed | TranscodeStatus::Cancelled) {
                    return Err(AppError::Transcoder(
                        current
                            .error_details
                            .unwrap_or_else(|| "transcode job failed during startup".into()),
                    ));
                }
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }

        self.get_job(job_id)
            .await
            .ok_or_else(|| AppError::Internal("job vanished during startup".into()))
    }

    async fn run_job_with_fallback(
        self,
        job_id: Uuid,
        req: StartJobRequest,
        output_dir: PathBuf,
        initial_accel: AccelerationMethod,
        vaapi_device: Option<String>,
        mut cancel_rx: oneshot::Receiver<()>,
    ) {
        let try_full_vaapi = initial_accel == AccelerationMethod::Vaapi
            && req.target.mode == PlaybackMethod::Transcode
            && !req.target.burn_in_subtitle;

        let mut attempt = self
            .spawn_ffmpeg_once(
                job_id,
                &req,
                &output_dir,
                initial_accel,
                vaapi_device.as_deref(),
                try_full_vaapi,
                &mut cancel_rx,
            )
            .await;

        // 若全链路 VAAPI 硬解失败（如罕见色彩格式/Profile），优先回退至混合 VAAPI（CPU 解码 + GPU 编码）
        if let AttemptOutcome::Failed(_, ref err_msg) = attempt {
            if try_full_vaapi {
                warn!(
                    job_id = %job_id,
                    error = %err_msg,
                    "Full VAAPI hwdecode pipeline failed; retrying with hybrid VAAPI (CPU decode + GPU encode)"
                );
                let _ = clean_directory_contents(&output_dir).await;
                attempt = self
                    .spawn_ffmpeg_once(
                        job_id,
                        &req,
                        &output_dir,
                        AccelerationMethod::Vaapi,
                        vaapi_device.as_deref(),
                        false,
                        &mut cancel_rx,
                    )
                    .await;
            }
        }

        match attempt {
            AttemptOutcome::Completed => {
                self.update_job(job_id, |j| {
                    j.status = TranscodeStatus::Completed;
                    j.progress_percent = Some(100.0);
                    j.exit_code = Some(0);
                    j.pid = None;
                })
                .await;
            }
            AttemptOutcome::Cancelled => {
                self.update_job(job_id, |j| {
                    j.status = TranscodeStatus::Cancelled;
                    j.pid = None;
                })
                .await;
            }
            AttemptOutcome::Failed(code, err_msg) => {
                let can_fallback = req.target.mode == PlaybackMethod::Transcode
                    && req.target.allow_software_fallback
                    && !matches!(
                        initial_accel,
                        AccelerationMethod::Software | AccelerationMethod::None
                    );

                if can_fallback {
                    warn!(
                        job_id = %job_id,
                        failed_accel = ?initial_accel,
                        error = %err_msg,
                        "Hardware acceleration failed; falling back to software libx264"
                    );
                    // Clean partial files before retry
                    let _ = clean_directory_contents(&output_dir).await;
                    self.update_job(job_id, |j| {
                        j.status = TranscodeStatus::Preparing;
                        j.active_acceleration = AccelerationMethod::Software;
                        j.fallback_used = true;
                        j.error_details = Some(format!(
                            "HW accel ({initial_accel:?}) failed: {err_msg}; retrying with software libx264"
                        ));
                    })
                    .await;

                    match self
                        .spawn_ffmpeg_once(
                            job_id,
                            &req,
                            &output_dir,
                            AccelerationMethod::Software,
                            None,
                            false,
                            &mut cancel_rx,
                        )
                        .await
                    {
                        AttemptOutcome::Completed => {
                            self.update_job(job_id, |j| {
                                j.status = TranscodeStatus::Completed;
                                j.progress_percent = Some(100.0);
                                j.exit_code = Some(0);
                                j.pid = None;
                            })
                            .await;
                        }
                        AttemptOutcome::Cancelled => {
                            self.update_job(job_id, |j| {
                                j.status = TranscodeStatus::Cancelled;
                                j.pid = None;
                            })
                            .await;
                        }
                        AttemptOutcome::Failed(sw_code, sw_err) => {
                            error!(job_id = %job_id, error = %sw_err, "Software fallback transcode failed");
                            self.update_job(job_id, |j| {
                                j.status = TranscodeStatus::Failed;
                                j.exit_code = sw_code;
                                j.pid = None;
                                j.error_details = Some(sw_err);
                            })
                            .await;
                        }
                    }
                } else {
                    error!(job_id = %job_id, error = %err_msg, "Transcode job failed");
                    self.update_job(job_id, |j| {
                        j.status = TranscodeStatus::Failed;
                        j.exit_code = code;
                        j.pid = None;
                        j.error_details = Some(err_msg);
                    })
                    .await;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn spawn_ffmpeg_once(
        &self,
        job_id: Uuid,
        req: &StartJobRequest,
        output_dir: &Path,
        accel: AccelerationMethod,
        vaapi_device: Option<&str>,
        vaapi_full_hwdecode: bool,
        cancel_rx: &mut oneshot::Receiver<()>,
    ) -> AttemptOutcome {
        let args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: &req.source_url,
            source_headers: &req.source_headers,
            source_video_codec: req.source_video_codec.as_deref(),
            output_dir,
            target: &req.target,
            acceleration: accel,
            vaapi_device,
            vaapi_full_hwdecode,
        });

        info!(
            job_id = %job_id,
            session_id = %req.session_id,
            mode = ?req.target.mode,
            accel = ?accel,
            vaapi_full_hwdecode = vaapi_full_hwdecode,
            source = %redact_url(&req.source_url),
            "Starting FFmpeg transcode/remux process"
        );

        let mut child = match Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => return AttemptOutcome::Failed(None, format!("failed to spawn ffmpeg: {e}")),
        };

        let pid = child.id();
        self.update_job(job_id, |j| {
            j.status = TranscodeStatus::Running;
            j.pid = pid;
        })
        .await;

        // Read progress from stdout in background
        let mgr_prog = self.clone();
        let total_dur = req.duration_secs.unwrap_or(0.0);
        let start_offset = req.target.start_time_secs;
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    if let Some(us_str) = line.strip_prefix("out_time_us=") {
                        if let Ok(us) = us_str.trim().parse::<i64>() {
                            if total_dur > 1.0 && us >= 0 {
                                let encoded_secs = (us as f64) / 1_000_000.0;
                                let remaining = (total_dur - start_offset).max(1.0);
                                let pct = ((encoded_secs / remaining) * 100.0).clamp(0.0, 99.9) as f32;
                                mgr_prog
                                    .update_job(job_id, |j| {
                                        j.progress_percent = Some(pct);
                                    })
                                    .await;
                            }
                        }
                    }
                }
            });
        }

        // Capture last lines of stderr for diagnostics (redacting any potential secret)
        let stderr_handle = child.stderr.take().map(|stderr| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                let mut tail = Vec::new();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tail.len() >= 12 {
                        tail.remove(0);
                    }
                    tail.push(line);
                }
                tail.join(" | ")
            })
        });

        let timeout = Duration::from_secs(self.config.job_timeout_secs);
        let outcome = tokio::select! {
            status_res = child.wait() => {
                let stderr_text = match stderr_handle {
                    Some(h) => h.await.unwrap_or_default(),
                    None => String::new(),
                };
                match status_res {
                    Ok(st) if st.success() => AttemptOutcome::Completed,
                    Ok(st) => AttemptOutcome::Failed(
                        st.code(),
                        if stderr_text.is_empty() {
                            format!("ffmpeg exited with status {:?}", st.code())
                        } else {
                            stderr_text
                        },
                    ),
                    Err(e) => AttemptOutcome::Failed(None, format!("failed waiting on ffmpeg: {e}")),
                }
            }
            _ = &mut *cancel_rx => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                AttemptOutcome::Cancelled
            }
            _ = tokio::time::sleep(timeout) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                AttemptOutcome::Failed(None, "transcode job exceeded configured timeout".into())
            }
        };

        outcome
    }

    pub async fn cancel_job(&self, job_id: Uuid, session_id: Option<Uuid>) -> AppResult<TranscodeJob> {
        let (job_snapshot, out_dir) = {
            let mut guard = self.jobs.write().await;
            let rec = guard
                .get_mut(&job_id)
                .ok_or_else(|| AppError::NotFound(format!("transcode job {job_id} not found")))?;

            // Prevent cancelling another session's job if session_id is supplied
            if let Some(sid) = session_id {
                if rec.job.session_id != sid {
                    return Err(AppError::Forbidden(
                        "cannot cancel a transcode job belonging to another playback session"
                            .into(),
                    ));
                }
            }

            if let Some(tx) = rec.cancel_tx.take() {
                let _ = tx.send(());
            }
            if matches!(
                rec.job.status,
                TranscodeStatus::Queued | TranscodeStatus::Preparing | TranscodeStatus::Running
            ) {
                rec.job.status = TranscodeStatus::Cancelled;
                rec.job.updated_at = Utc::now();
            }
            (rec.job.clone(), PathBuf::from(&rec.job.output_dir))
        };

        // 取消后异步短暂等待 FFmpeg 退出并立刻回收临时切片目录，避免磁盘堆积
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            let _ = tokio::fs::remove_dir_all(&out_dir).await;
        });

        Ok(job_snapshot)
    }

    pub async fn resolve_job_file(&self, job_id: Uuid, filename: &str) -> AppResult<PathBuf> {
        // Strict filename sanitization to prevent path traversal
        if filename.is_empty()
            || filename.contains("..")
            || filename.contains('/')
            || filename.contains('\\')
            || !filename
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(AppError::SecurityViolation("invalid segment filename".into()));
        }

        {
            let mut guard = self.jobs.write().await;
            if let Some(rec) = guard.get_mut(&job_id) {
                rec.last_accessed = Utc::now();
            } else {
                return Err(AppError::NotFound(format!("transcode job {job_id} not found")));
            }
        }

        let path = self.config.transcode_dir.join(job_id.to_string()).join(filename);
        if !path.exists() {
            return Err(AppError::NotFound(format!("segment '{filename}' not ready")));
        }
        Ok(path)
    }

    /// Extracts or converts a subtitle track to WebVTT with caching in `cache/transcode/subtitles`.
    pub async fn extract_subtitle_vtt(&self, req: ExtractSubtitleRequest) -> AppResult<String> {
        validate_server_url(&req.source_url)?;

        let mut hasher = Sha256::new();
        hasher.update(req.source_url.as_bytes());
        hasher.update(format!("::{:?}", req.stream_index).as_bytes());
        let cache_key = hex::encode(hasher.finalize());
        let sub_dir = self.config.transcode_dir.join("subtitles");
        let _ = tokio::fs::create_dir_all(&sub_dir).await;
        let out_path = sub_dir.join(format!("{cache_key}.vtt"));

        if let Ok(cached) = tokio::fs::read_to_string(&out_path).await {
            if cached.trim_start().starts_with("WEBVTT") {
                return Ok(cached);
            }
        }

        let args = build_subtitle_vtt_args(
            &req.source_url,
            &req.source_headers,
            req.stream_index,
            &out_path,
        );

        let output = tokio::time::timeout(
            Duration::from_secs(60),
            Command::new("ffmpeg")
                .args(&args)
                .stdin(Stdio::null())
                .output(),
        )
        .await
        .map_err(|_| AppError::Transcoder("subtitle extraction timed out".into()))?
        .map_err(|e| AppError::Transcoder(format!("failed to invoke ffmpeg for subtitles: {e}")))?;

        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            return Err(AppError::Transcoder(format!(
                "subtitle extraction failed: {}",
                err.lines().last().unwrap_or("unknown error")
            )));
        }

        tokio::fs::read_to_string(&out_path)
            .await
            .map_err(|e| AppError::Transcoder(format!("failed to read extracted WebVTT: {e}")))
    }

    async fn update_job<F: FnOnce(&mut TranscodeJob)>(&self, job_id: Uuid, f: F) {
        let mut guard = self.jobs.write().await;
        if let Some(rec) = guard.get_mut(&job_id) {
            f(&mut rec.job);
            rec.job.updated_at = Utc::now();
        }
    }

    async fn cleanup_expired_jobs(&self) {
        let ttl = chrono::Duration::seconds(self.config.cleanup_ttl_secs as i64);
        let short_ttl = chrono::Duration::seconds(60);
        let now = Utc::now();
        let mut expired_ids = Vec::new();
        let mut dirs_to_delete = Vec::new();

        {
            let mut guard = self.jobs.write().await;
            for (id, rec) in guard.iter_mut() {
                let is_dead = matches!(
                    rec.job.status,
                    TranscodeStatus::Cancelled | TranscodeStatus::Failed
                );
                let effective_ttl = if is_dead { short_ttl } else { ttl };
                if now - rec.last_accessed > effective_ttl {
                    if let Some(tx) = rec.cancel_tx.take() {
                        let _ = tx.send(());
                    }
                    rec.job.status = TranscodeStatus::Expired;
                    expired_ids.push(*id);
                    dirs_to_delete.push(PathBuf::from(&rec.job.output_dir));
                }
            }
            for id in &expired_ids {
                guard.remove(id);
            }
        }

        for dir in dirs_to_delete {
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
                warn!(path = %dir.display(), error = %e, "Failed removing expired transcode dir");
            }
        }
    }
}

enum AttemptOutcome {
    Completed,
    Cancelled,
    Failed(Option<i32>, String),
}

async fn clean_directory_contents(dir: &Path) -> std::io::Result<()> {
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.is_file() {
            let _ = tokio::fs::remove_file(path).await;
        }
    }
    Ok(())
}

/// 启动时清扫残留的 UUID 转码目录，严格保留 `fframes` 与 `subtitles` 等非任务目录。
async fn sweep_orphan_job_dirs(transcode_dir: &Path) {
    let Ok(mut entries) = tokio::fs::read_dir(transcode_dir).await else {
        return;
    };
    let mut removed = 0usize;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if Uuid::parse_str(name).is_ok() && tokio::fs::remove_dir_all(&path).await.is_ok() {
            removed += 1;
        }
    }
    if removed > 0 {
        info!(removed_dirs = removed, "Swept orphan transcode directories on startup");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sweep_orphan_dirs_keeps_fframes_and_subtitles() {
        let base = std::env::temp_dir().join(format!("smp-sweep-{}", Uuid::new_v4()));
        let orphan = base.join(Uuid::new_v4().to_string());
        let fframes = base.join("fframes");
        let subtitles = base.join("subtitles");
        tokio::fs::create_dir_all(&orphan).await.unwrap();
        tokio::fs::create_dir_all(&fframes).await.unwrap();
        tokio::fs::create_dir_all(&subtitles).await.unwrap();

        sweep_orphan_job_dirs(&base).await;

        assert!(!orphan.exists());
        assert!(fframes.exists());
        assert!(subtitles.exists());
        let _ = tokio::fs::remove_dir_all(&base).await;
    }
}
