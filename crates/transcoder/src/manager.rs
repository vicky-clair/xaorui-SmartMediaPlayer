//! FFmpeg 转码/封装任务生命周期管理器。
//! 负责并发上限控制、硬件加速失败自动软解回退、超时与取消清理、防孤儿进程以及 WebVTT 字幕提取缓存。

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use smp_core::{
    redact_text_secrets, redact_url, validate_server_url, AccelerationMethod, AppError, AppResult,
    HardwareReport, PlaybackMethod, TranscodeJob, TranscodeStatus,
};
use smp_hardware::{first_vaapi_device, probe_hardware};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{oneshot, watch, RwLock};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::ffmpeg_args::{
    build_hls_ffmpeg_args, build_subtitle_vtt_args, codec_supports_vaapi_hwdecode, FfmpegBuildInput,
};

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

pub use smp_core::{
    ExtractSubtitleRequest, RenderStudioClipRequest, RenderStudioClipResponse, StartJobRequest,
};

struct ActiveJobRecord {
    job: TranscodeJob,
    cancel_tx: Option<oneshot::Sender<()>>,
    done_rx: watch::Receiver<bool>,
    last_accessed: DateTime<Utc>,
}

/// 转码子系统核心管理器（线程安全，供 Axum 路由共享）。
#[derive(Clone)]
pub struct TranscodeManager {
    config: TranscoderConfig,
    hardware: Arc<RwLock<HardwareReport>>,
    jobs: Arc<RwLock<HashMap<Uuid, ActiveJobRecord>>>,
    /// 限制工坊上传重编码并发为 1（防止多路重编码打满 CPU/GPU，GFR-009）
    studio_semaphore: Arc<tokio::sync::Semaphore>,
    /// 限制外挂/内封字幕 FFmpeg 提取并发为 2（GFR-009）
    subtitle_semaphore: Arc<tokio::sync::Semaphore>,
}

impl TranscodeManager {
    pub async fn new(config: TranscoderConfig) -> AppResult<Self> {
        tokio::fs::create_dir_all(&config.transcode_dir)
            .await
            .map_err(|e| AppError::Transcoder(format!("failed to create transcode dir: {e}")))?;
        tokio::fs::create_dir_all(config.transcode_dir.join("subtitles"))
            .await
            .map_err(|e| {
                AppError::Transcoder(format!("failed to create subtitle cache dir: {e}"))
            })?;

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
            studio_semaphore: Arc::new(tokio::sync::Semaphore::new(1)),
            subtitle_semaphore: Arc::new(tokio::sync::Semaphore::new(2)),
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
        // 强制校验转码输入仅允许指向内部桥接端点且不得携带上游媒体服务器认证头（GFR-002 / ADR-0006 §1）
        validate_transcoder_bridge_source(&req.source_url, &req.source_headers)?;

        // 校验文本字幕烧录文件名（若提供，严格限制在 subtitles/ 缓存目录内，杜绝路径穿越）
        let burn_in_sub_path = match req
            .burn_in_subtitle_file
            .as_deref()
            .filter(|s| !s.is_empty())
        {
            Some(fname) => {
                let safe = sanitize_single_subtitle_filename(fname)?;
                let full = self.config.transcode_dir.join("subtitles").join(safe);
                if !full.is_file() {
                    return Err(AppError::BadRequest(
                        "requested burn-in text subtitle file not found in cache".into(),
                    ));
                }
                Some(full)
            }
            None => None,
        };

        // 严禁静默丢弃字幕：请求了烧录字幕时必须具备内封图形字幕序号或已提取的文本字幕文件之一
        if req.target.mode == PlaybackMethod::Transcode
            && req.target.burn_in_subtitle
            && req.target.subtitle_stream_index.is_none()
            && burn_in_sub_path.is_none()
        {
            return Err(AppError::BadRequest(
                "burn_in_subtitle requested without a valid embedded image subtitle stream or cached text subtitle file".into(),
            ));
        }

        // Enforce configured output limits
        if let Some(h) = req.target.max_height {
            req.target.max_height = Some(h.min(self.config.max_output_height));
        }
        if let Some(b) = req.target.video_bitrate_kbps {
            req.target.video_bitrate_kbps = Some(b.min(self.config.max_video_bitrate_kbps));
        }

        let job_id = Uuid::new_v4();
        let output_dir = self.config.transcode_dir.join(job_id.to_string());

        let hw_report = self.hardware.read().await.clone();
        let vaapi_device = first_vaapi_device(&hw_report);

        let initial_accel = if req.target.mode == PlaybackMethod::Remux {
            AccelerationMethod::None
        } else if req.target.preferred_acceleration == AccelerationMethod::None {
            hw_report.recommended_acceleration
        } else {
            req.target.preferred_acceleration
        };

        let try_full_vaapi_init = initial_accel == AccelerationMethod::Vaapi
            && req.target.mode == PlaybackMethod::Transcode
            && !req.target.burn_in_subtitle
            && burn_in_sub_path.is_none()
            && codec_supports_vaapi_hwdecode(
                req.source_video_codec.as_deref(),
                req.source_video_profile.as_deref(),
                req.source_video_bit_depth,
            );
        let initial_decode_mode =
            compute_decode_mode(req.target.mode, initial_accel, try_full_vaapi_init);

        let now = Utc::now();
        let job = TranscodeJob {
            job_id,
            session_id: req.session_id,
            source_ref: redact_url(&req.source_url),
            target: req.target.clone(),
            status: TranscodeStatus::Preparing,
            active_acceleration: initial_accel,
            decode_mode: initial_decode_mode,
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
        let (done_tx, done_rx) = watch::channel(false);

        // 单写锁内原子完成「并发上限检查 + 占位登记」，彻底消除 TOCTOU 竞态突破并发上限
        {
            let mut guard = self.jobs.write().await;
            let running_count = guard
                .values()
                .filter(|r| {
                    matches!(
                        r.job.status,
                        TranscodeStatus::Preparing | TranscodeStatus::Running
                    )
                })
                .count();
            if running_count >= self.config.max_concurrent_jobs {
                return Err(AppError::Conflict(format!(
                    "maximum concurrent transcode jobs ({}) reached",
                    self.config.max_concurrent_jobs
                )));
            }
            guard.insert(
                job_id,
                ActiveJobRecord {
                    job: job.clone(),
                    cancel_tx: Some(cancel_tx),
                    done_rx,
                    last_accessed: now,
                },
            );
        }

        if let Err(e) = tokio::fs::create_dir_all(&output_dir).await {
            self.jobs.write().await.remove(&job_id);
            return Err(AppError::Transcoder(format!(
                "failed to create job dir: {e}"
            )));
        }

        let mgr = self.clone();
        let out_dir_clone = output_dir.clone();
        tokio::spawn(async move {
            mgr.run_job_with_fallback(
                job_id,
                req,
                burn_in_sub_path,
                out_dir_clone,
                initial_accel,
                vaapi_device,
                cancel_rx,
                done_tx,
            )
            .await;
        });

        // 等待最多 25 秒直到 index.m3u8 写出首个切片（常规影片 ~0.3s 即返回，超大 FLV 拖拽定位亦有充裕时间）
        let playlist_path = output_dir.join("index.m3u8");
        let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
        while tokio::time::Instant::now() < deadline {
            if let Ok(content) = tokio::fs::read_to_string(&playlist_path).await {
                if content.contains("#EXTINF:") {
                    break;
                }
            }
            if let Some(current) = self.get_job(job_id).await {
                if matches!(
                    current.status,
                    TranscodeStatus::Failed | TranscodeStatus::Cancelled
                ) {
                    return Err(AppError::Transcoder(
                        current
                            .error_details
                            .unwrap_or_else(|| "transcode job failed during startup".into()),
                    ));
                }
            }
            tokio::time::sleep(Duration::from_millis(80)).await;
        }

        self.get_job(job_id)
            .await
            .ok_or_else(|| AppError::Internal("job vanished during startup".into()))
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_job_with_fallback(
        self,
        job_id: Uuid,
        req: StartJobRequest,
        burn_in_sub_path: Option<PathBuf>,
        output_dir: PathBuf,
        initial_accel: AccelerationMethod,
        vaapi_device: Option<String>,
        mut cancel_rx: oneshot::Receiver<()>,
        done_tx: watch::Sender<bool>,
    ) {
        // 全生命周期共享同一个超时截止时间，避免多次回退使总耗时膨胀至 3×timeout
        let job_deadline =
            tokio::time::Instant::now() + Duration::from_secs(self.config.job_timeout_secs);
        let try_full_vaapi = initial_accel == AccelerationMethod::Vaapi
            && req.target.mode == PlaybackMethod::Transcode
            && !req.target.burn_in_subtitle
            && burn_in_sub_path.is_none()
            && codec_supports_vaapi_hwdecode(
                req.source_video_codec.as_deref(),
                req.source_video_profile.as_deref(),
                req.source_video_bit_depth,
            );

        let mut attempt = self
            .spawn_ffmpeg_once(
                job_id,
                &req,
                burn_in_sub_path.as_deref(),
                &output_dir,
                initial_accel,
                vaapi_device.as_deref(),
                try_full_vaapi,
                job_deadline,
                &mut cancel_rx,
            )
            .await;

        // 若全链路 VAAPI 硬解失败（如罕见色彩格式/Profile），优先回退至混合 VAAPI（CPU 解码 + GPU 编码）
        if let AttemptOutcome::Failed(_, ref err_msg) = attempt {
            if try_full_vaapi && tokio::time::Instant::now() < job_deadline {
                warn!(
                    job_id = %job_id,
                    error = %err_msg,
                    "Full VAAPI hwdecode pipeline failed; retrying with hybrid VAAPI (CPU decode + GPU encode)"
                );
                let _ = clean_directory_contents(&output_dir).await;
                self.update_job(job_id, |j| {
                    j.decode_mode = smp_core::DecodeMode::HybridCpuDecode;
                })
                .await;
                attempt = self
                    .spawn_ffmpeg_once(
                        job_id,
                        &req,
                        burn_in_sub_path.as_deref(),
                        &output_dir,
                        AccelerationMethod::Vaapi,
                        vaapi_device.as_deref(),
                        false,
                        job_deadline,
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
                    && tokio::time::Instant::now() < job_deadline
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
                        j.decode_mode = smp_core::DecodeMode::Software;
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
                            burn_in_sub_path.as_deref(),
                            &output_dir,
                            AccelerationMethod::Software,
                            None,
                            false,
                            job_deadline,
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
        let _ = done_tx.send(true);
    }

    #[allow(clippy::too_many_arguments)]
    async fn spawn_ffmpeg_once(
        &self,
        job_id: Uuid,
        req: &StartJobRequest,
        burn_in_subtitle_path: Option<&Path>,
        output_dir: &Path,
        accel: AccelerationMethod,
        vaapi_device: Option<&str>,
        vaapi_full_hwdecode: bool,
        job_deadline: tokio::time::Instant,
        cancel_rx: &mut oneshot::Receiver<()>,
    ) -> AttemptOutcome {
        let args = build_hls_ffmpeg_args(&FfmpegBuildInput {
            source_url: &req.source_url,
            source_headers: &req.source_headers,
            source_video_codec: req.source_video_codec.as_deref(),
            source_video_profile: req.source_video_profile.as_deref(),
            source_video_bit_depth: req.source_video_bit_depth,
            burn_in_subtitle_path,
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
                                let pct =
                                    ((encoded_secs / remaining) * 100.0).clamp(0.0, 99.9) as f32;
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

        // Capture last lines of stderr for diagnostics (redacting any credentials/tokens)
        let stderr_handle = child.stderr.take().map(|stderr| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                let mut tail = Vec::new();
                while let Ok(Some(line)) = reader.next_line().await {
                    if tail.len() >= 12 {
                        tail.remove(0);
                    }
                    tail.push(redact_text_secrets(&line));
                }
                tail.join(" | ")
            })
        });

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
            _ = tokio::time::sleep_until(job_deadline) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                AttemptOutcome::Failed(None, "transcode job exceeded configured timeout".into())
            }
        };

        outcome
    }

    pub async fn cancel_job(
        &self,
        job_id: Uuid,
        session_id: Option<Uuid>,
    ) -> AppResult<TranscodeJob> {
        let (job_snapshot, out_dir, mut done_rx) = {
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
                TranscodeStatus::Preparing | TranscodeStatus::Running
            ) {
                rec.job.status = TranscodeStatus::Cancelled;
                rec.job.updated_at = Utc::now();
            }
            (
                rec.job.clone(),
                PathBuf::from(&rec.job.output_dir),
                rec.done_rx.clone(),
            )
        };

        // 取消后等待子进程真正退出信号（最多 5 秒）后再删除临时切片目录，避免 FFmpeg 尚未退出仍继续写入
        tokio::spawn(async move {
            let _ =
                tokio::time::timeout(Duration::from_secs(5), done_rx.wait_for(|done| *done)).await;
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
            return Err(AppError::SecurityViolation(
                "invalid segment filename".into(),
            ));
        }

        {
            let mut guard = self.jobs.write().await;
            if let Some(rec) = guard.get_mut(&job_id) {
                rec.last_accessed = Utc::now();
            } else {
                return Err(AppError::NotFound(format!(
                    "transcode job {job_id} not found"
                )));
            }
        }

        let path = self
            .config
            .transcode_dir
            .join(job_id.to_string())
            .join(filename);

        // 若任务仍在运行且请求的是 index.m3u8（超大 FLV 拖拽首片可能超过 start_job 等待窗口），
        // 在此处平滑长轮询等待首片生成，避免立刻返回 404 导致浏览器抛出 Shaka Error 1001。
        let is_manifest = filename == "index.m3u8";
        let wait_limit = if is_manifest {
            Duration::from_secs(20)
        } else {
            Duration::from_secs(3)
        };
        let deadline = tokio::time::Instant::now() + wait_limit;

        loop {
            let ready = if is_manifest {
                tokio::fs::read_to_string(&path)
                    .await
                    .map(|c| c.contains("#EXTINF:"))
                    .unwrap_or(false)
            } else {
                path.exists()
            };
            if ready {
                return Ok(path);
            }

            let still_active = {
                let guard = self.jobs.read().await;
                guard.get(&job_id).map(|rec| {
                    matches!(
                        rec.job.status,
                        TranscodeStatus::Preparing | TranscodeStatus::Running
                    )
                })
            };

            match still_active {
                Some(true) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                _ => {
                    return Err(AppError::NotFound(format!(
                        "segment '{filename}' not ready"
                    )));
                }
            }
        }
    }

    /// Extracts or converts a subtitle track to WebVTT with caching in `cache/transcode/subtitles`.
    pub async fn extract_subtitle_vtt(&self, req: ExtractSubtitleRequest) -> AppResult<String> {
        let sub_dir = self.config.transcode_dir.join("subtitles");
        let _ = tokio::fs::create_dir_all(&sub_dir).await;

        let (ffmpeg_input, ffmpeg_headers, stream_index, cache_key) = if let Some(local_name) =
            req.local_subtitle_file.as_deref().filter(|s| !s.is_empty())
        {
            let safe = sanitize_single_subtitle_filename(local_name)?;
            let local_path = sub_dir.join(&safe);
            let raw_bytes = tokio::fs::read(&local_path).await.map_err(|_| {
                AppError::BadRequest("requested local subtitle file not found in cache".into())
            })?;
            let mut hasher = Sha256::new();
            hasher.update(b"local-sub-v1:");
            hasher.update(&raw_bytes);
            let key = hex::encode(hasher.finalize());
            (
                local_path.to_string_lossy().into_owned(),
                Vec::<(String, String)>::new(),
                None,
                key,
            )
        } else {
            // 仅允许通过内部桥接端点提取内封字幕，拒绝原始上游 URL 与上游凭据进入 FFmpeg argv
            validate_transcoder_bridge_source(&req.source_url, &req.source_headers)?;
            let mut hasher = Sha256::new();
            hasher.update(req.source_url.as_bytes());
            hasher.update(format!("::{:?}", req.stream_index).as_bytes());
            let key = hex::encode(hasher.finalize());
            (
                req.source_url.clone(),
                req.source_headers.clone(),
                req.stream_index,
                key,
            )
        };

        let out_path = sub_dir.join(format!("{cache_key}.vtt"));

        if let Ok(cached) = tokio::fs::read_to_string(&out_path).await {
            if cached.trim_start().starts_with("WEBVTT") {
                return Ok(cached);
            }
        }

        // 字幕 FFmpeg 提取并发限流（上限 2，等待 15 秒）+ 临时文件原子 rename 防并发写损坏（GFR-009）
        let _sub_permit = tokio::time::timeout(
            Duration::from_secs(15),
            self.subtitle_semaphore.clone().acquire_owned(),
        )
        .await
        .map_err(|_| AppError::Conflict("subtitle extraction queue is busy; please retry".into()))?
        .map_err(|_| AppError::Transcoder("subtitle semaphore closed".into()))?;

        // 二次检查缓存（若前序并发请求已完成写入，直接命中缓存）
        if let Ok(cached) = tokio::fs::read_to_string(&out_path).await {
            if cached.trim_start().starts_with("WEBVTT") {
                return Ok(cached);
            }
        }

        let tmp_out = sub_dir.join(format!("{cache_key}.{}.tmp.vtt", Uuid::new_v4().simple()));
        let args = build_subtitle_vtt_args(&ffmpeg_input, &ffmpeg_headers, stream_index, &tmp_out);

        let child = Command::new("ffmpeg")
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                AppError::Transcoder(format!("failed to invoke ffmpeg for subtitles: {e}"))
            })?;

        let output =
            match tokio::time::timeout(Duration::from_secs(60), child.wait_with_output()).await {
                Ok(Ok(o)) => o,
                Ok(Err(e)) => {
                    let _ = tokio::fs::remove_file(&tmp_out).await;
                    return Err(AppError::Transcoder(format!(
                        "failed waiting ffmpeg subtitle extraction: {e}"
                    )));
                }
                Err(_) => {
                    let _ = tokio::fs::remove_file(&tmp_out).await;
                    return Err(AppError::Transcoder("subtitle extraction timed out".into()));
                }
            };

        if !output.status.success() {
            let _ = tokio::fs::remove_file(&tmp_out).await;
            let err = redact_text_secrets(&String::from_utf8_lossy(&output.stderr));
            return Err(AppError::Transcoder(format!(
                "subtitle extraction failed: {}",
                err.lines().last().unwrap_or("unknown error")
            )));
        }

        if let Err(e) = tokio::fs::rename(&tmp_out, &out_path).await {
            // Windows 上若目标已被并发写入覆盖，先尝试读取结果再清理临时文件
            let _ = tokio::fs::remove_file(&tmp_out).await;
            if let Ok(cached) = tokio::fs::read_to_string(&out_path).await {
                if cached.trim_start().starts_with("WEBVTT") {
                    return Ok(cached);
                }
            }
            return Err(AppError::Transcoder(format!(
                "failed committing extracted WebVTT: {e}"
            )));
        }

        tokio::fs::read_to_string(&out_path)
            .await
            .map_err(|e| AppError::Transcoder(format!("failed to read extracted WebVTT: {e}")))
    }

    /// 渲染工坊上传的本地短视频为快启 H.264/AAC MP4（可选裁剪、可选前置拼接 6 秒影院片头、自动生成 16:9 封面）。
    /// 优先使用已验证的 Intel VAAPI 硬件编码，失败时自动回退至软件 `libx264`。
    pub async fn render_studio_clip(
        &self,
        req: RenderStudioClipRequest,
    ) -> AppResult<RenderStudioClipResponse> {
        // 并发上限 = 1，防止并发工坊渲染打满主机算力（GFR-009）
        let _studio_permit = self
            .studio_semaphore
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                AppError::Conflict(
                    "another studio upload render is already running; please wait".into(),
                )
            })?;
        // 服务端总超时预算收敛至 275s（严格低于客户端 315s HTTP 超时，防止提前删源临时文件，GFR-009）
        let studio_deadline = tokio::time::Instant::now() + Duration::from_secs(275);

        let fframes_dir = self.config.transcode_dir.join("fframes");
        tokio::fs::create_dir_all(&fframes_dir)
            .await
            .map_err(|e| AppError::Transcoder(format!("failed creating fframes dir: {e}")))?;

        let input_path = resolve_safe_fframes_rel(&fframes_dir, &req.input_rel_path)?;
        if !input_path.is_file() {
            return Err(AppError::NotFound("uploaded source video not found".into()));
        }
        let intro_path = match req.intro_rel_path.as_deref().filter(|s| !s.is_empty()) {
            Some(rel) => {
                let p = resolve_safe_fframes_rel(&fframes_dir, rel)?;
                if !p.is_file() {
                    return Err(AppError::NotFound(
                        "intro clip for concatenation not found".into(),
                    ));
                }
                Some(p)
            }
            None => None,
        };

        let out_name = sanitize_single_filename(&req.output_filename, "mp4")?;
        let poster_name = sanitize_single_filename(&req.poster_filename, "png")?;
        let out_path = fframes_dir.join(&out_name);
        let poster_path = fframes_dir.join(&poster_name);

        let target_h = match req.max_height {
            0..=540 => 480u32,
            541..=800 => 720u32,
            _ => 1080u32,
        };
        let target_w = match target_h {
            480 => 854u32,
            720 => 1280u32,
            _ => 1920u32,
        };

        let (src_duration, has_audio) = probe_local_video(&input_path).await?;
        let start_secs = req.start_secs.filter(|v| v.is_finite() && *v > 0.0);
        let dur_secs = req
            .duration_secs
            .filter(|v| v.is_finite() && *v >= 1.0)
            .map(|v| v.min(1800.0));

        let hw_report = self.hardware.read().await.clone();
        let vaapi_dev = first_vaapi_device(&hw_report);
        let try_vaapi =
            hw_report.recommended_acceleration == AccelerationMethod::Vaapi && vaapi_dev.is_some();

        let mut active_accel = if try_vaapi {
            AccelerationMethod::Vaapi
        } else {
            AccelerationMethod::Software
        };

        let build_args = |use_vaapi: bool| -> Vec<String> {
            let mut args = vec![
                "-hide_banner".to_string(),
                "-loglevel".to_string(),
                "warning".to_string(),
                "-nostdin".to_string(),
                "-y".to_string(),
            ];
            if use_vaapi {
                if let Some(ref dev) = vaapi_dev {
                    args.extend(["-vaapi_device".into(), dev.clone()]);
                }
            }

            if let Some(ref intro) = intro_path {
                args.extend(["-i".into(), intro.to_string_lossy().into_owned()]);
                if let Some(ss) = start_secs {
                    args.extend(["-ss".into(), format!("{ss:.3}")]);
                }
                if let Some(t) = dur_secs {
                    args.extend(["-t".into(), format!("{t:.3}")]);
                }
                args.extend(["-i".into(), input_path.to_string_lossy().into_owned()]);

                let v_norm = format!(
                    "scale={target_w}:{target_h}:force_original_aspect_ratio=decrease,pad={target_w}:{target_h}:(ow-iw)/2:(oh-ih)/2:black,setsar=1,fps=30,format=yuv420p"
                );
                let v_post = if use_vaapi {
                    ",format=nv12,hwupload"
                } else {
                    ",format=yuv420p"
                };

                let filter = if has_audio {
                    format!(
                        "[0:v]{v_norm}[v0];[1:v]{v_norm}[v1];[0:a]aformat=sample_rates=48000:channel_layouts=stereo[a0];[1:a]aformat=sample_rates=48000:channel_layouts=stereo[a1];[v0][a0][v1][a1]concat=n=2:v=1:a=1[vcat][aout];[vcat]null{v_post}[vout]"
                    )
                } else {
                    let clip_dur = dur_secs.unwrap_or(src_duration.max(1.0));
                    format!(
                        "[0:v]{v_norm}[v0];[1:v]{v_norm}[v1];[0:a]aformat=sample_rates=48000:channel_layouts=stereo[a0];anullsrc=r=48000:cl=stereo,atrim=duration={clip_dur:.3}[a1];[v0][a0][v1][a1]concat=n=2:v=1:a=1[vcat][aout];[vcat]null{v_post}[vout]"
                    )
                };
                args.extend([
                    "-filter_complex".into(),
                    filter,
                    "-map".into(),
                    "[vout]".into(),
                    "-map".into(),
                    "[aout]".into(),
                ]);
            } else {
                if let Some(ss) = start_secs {
                    args.extend(["-ss".into(), format!("{ss:.3}")]);
                }
                if let Some(t) = dur_secs {
                    args.extend(["-t".into(), format!("{t:.3}")]);
                }
                args.extend(["-i".into(), input_path.to_string_lossy().into_owned()]);
                args.extend(["-map".into(), "0:v:0".into()]);
                if has_audio {
                    args.extend(["-map".into(), "0:a:0?".into()]);
                }
                let vf = if use_vaapi {
                    format!("scale=-2:'min(ih,{target_h})',format=nv12,hwupload")
                } else {
                    format!("scale=-2:'min(ih,{target_h})',format=yuv420p")
                };
                args.extend(["-vf".into(), vf]);
            }

            if use_vaapi {
                let qp = match target_h {
                    480 => "26",
                    720 => "24",
                    _ => "22",
                };
                args.extend([
                    "-c:v".into(),
                    "h264_vaapi".into(),
                    "-rc_mode".into(),
                    "CQP".into(),
                    "-qp".into(),
                    qp.into(),
                ]);
            } else {
                let crf = match target_h {
                    480 => "24",
                    720 => "22",
                    _ => "21",
                };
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
                    crf.into(),
                ]);
            }

            if has_audio || intro_path.is_some() {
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
            } else {
                args.push("-an".into());
            }

            args.extend([
                "-sn".into(),
                "-movflags".into(),
                "+faststart".into(),
                out_path.to_string_lossy().into_owned(),
            ]);
            args
        };

        info!(
            output = %out_name,
            max_height = target_h,
            prepend_intro = intro_path.is_some(),
            accel = ?active_accel,
            "Rendering uploaded studio clip via FFmpeg"
        );

        let rem_first = studio_deadline
            .saturating_duration_since(tokio::time::Instant::now())
            .as_secs()
            .min(if try_vaapi { 120 } else { 230 })
            .max(1);
        let first_out = run_ffmpeg_with_timeout(&build_args(try_vaapi), rem_first).await;
        if let Err(hw_err) = first_out {
            if try_vaapi {
                let rem_sw = studio_deadline
                    .saturating_duration_since(tokio::time::Instant::now())
                    .as_secs();
                if rem_sw < 15 {
                    return Err(AppError::Transcoder(
                        "studio render exceeded total time budget before software fallback".into(),
                    ));
                }
                warn!(error = %hw_err, "VAAPI studio render failed; retrying with software libx264");
                let _ = tokio::fs::remove_file(&out_path).await;
                active_accel = AccelerationMethod::Software;
                run_ffmpeg_with_timeout(&build_args(false), rem_sw.min(130)).await?;
            } else {
                return Err(hw_err);
            }
        }

        let (final_dur, _) = probe_local_video(&out_path)
            .await
            .unwrap_or((src_duration.max(1.0), has_audio));

        // 抽取一帧 16:9 缩略图封面（若前置拼接了 6 秒片头，优先取正片第 1 秒）
        let poster_ts = if intro_path.is_some() && final_dur > 7.5 {
            7.0
        } else {
            (final_dur * 0.2).clamp(0.2, 2.0)
        };
        let poster_args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-nostdin".to_string(),
            "-y".to_string(),
            "-ss".to_string(),
            format!("{poster_ts:.2}"),
            "-i".to_string(),
            out_path.to_string_lossy().into_owned(),
            "-frames:v".to_string(),
            "1".to_string(),
            "-vf".to_string(),
            "scale=640:-2".to_string(),
            poster_path.to_string_lossy().into_owned(),
        ];
        let rem_poster = studio_deadline
            .saturating_duration_since(tokio::time::Instant::now())
            .as_secs()
            .min(15);
        let poster_generated = rem_poster >= 5
            && run_ffmpeg_with_timeout(&poster_args, rem_poster)
                .await
                .is_ok()
            && poster_path.exists();

        let meta = tokio::fs::metadata(&out_path)
            .await
            .map_err(|e| AppError::Transcoder(format!("rendered output missing: {e}")))?;

        Ok(RenderStudioClipResponse {
            duration_secs: final_dur,
            size_bytes: meta.len(),
            acceleration: active_accel,
            poster_generated,
        })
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
        let mut dirs_to_delete: Vec<(PathBuf, watch::Receiver<bool>)> = Vec::new();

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
                    dirs_to_delete.push((PathBuf::from(&rec.job.output_dir), rec.done_rx.clone()));
                }
            }
            for id in &expired_ids {
                guard.remove(id);
            }
        }

        // 先等待 FFmpeg 子进程确认退出（上限 5 秒）再删除目录，防止竞态与残留（GFR-009）
        for (dir, mut done_rx) in dirs_to_delete {
            let _ = tokio::time::timeout(Duration::from_secs(5), done_rx.wait_for(|d| *d)).await;
            if !dir.exists() {
                continue;
            }
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
                warn!(path = %dir.display(), error = %e, "Failed removing expired transcode dir");
            }
        }

        // 定期清理 subtitles/ 目录中超过 24 小时的过期字幕缓存，避免磁盘无界增长（GFR-009）
        cleanup_expired_subtitles(
            &self.config.transcode_dir.join("subtitles"),
            Duration::from_secs(24 * 3600),
        )
        .await;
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
        info!(
            removed_dirs = removed,
            "Swept orphan transcode directories on startup"
        );
    }
}

async fn cleanup_expired_subtitles(sub_dir: &Path, max_age: Duration) {
    let Ok(mut rd) = tokio::fs::read_dir(sub_dir).await else {
        return;
    };
    while let Ok(Some(ent)) = rd.next_entry().await {
        let path = ent.path();
        if !path.is_file() {
            continue;
        }
        if let Ok(meta) = ent.metadata().await {
            if let Ok(modified) = meta.modified() {
                if modified.elapsed().unwrap_or_default() > max_age {
                    let _ = tokio::fs::remove_file(&path).await;
                }
            }
        }
    }
}

async fn run_ffmpeg_with_timeout(args: &[String], timeout_secs: u64) -> AppResult<()> {
    let child = Command::new("ffmpeg")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AppError::Transcoder(format!("failed spawning ffmpeg: {e}")))?;

    let output = tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait_with_output())
        .await
        .map_err(|_| AppError::Transcoder("studio render timed out".into()))?
        .map_err(|e| AppError::Transcoder(format!("failed waiting ffmpeg: {e}")))?;

    if !output.status.success() {
        let stderr = redact_text_secrets(&String::from_utf8_lossy(&output.stderr));
        let tail = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg exited with non-zero status");
        return Err(AppError::Transcoder(format!(
            "studio render failed: {tail}"
        )));
    }
    Ok(())
}

/// 使用 ffprobe 检测本地上传短视频的时长与是否包含音轨（强制 `.kill_on_drop(true)`，GFR-009）。
async fn probe_local_video(path: &Path) -> AppResult<(f64, bool)> {
    let child = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=codec_type",
            "-of",
            "json",
            &path.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AppError::Transcoder(format!("failed invoking ffprobe: {e}")))?;

    let out = tokio::time::timeout(Duration::from_secs(15), child.wait_with_output())
        .await
        .map_err(|_| AppError::Transcoder("ffprobe timed out on uploaded file".into()))?
        .map_err(|e| AppError::Transcoder(format!("failed waiting ffprobe: {e}")))?;

    if !out.status.success() {
        return Err(AppError::BadRequest(
            "uploaded file is not a valid video readable by FFmpeg".into(),
        ));
    }

    let val: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| AppError::Transcoder(format!("invalid ffprobe json: {e}")))?;
    let duration = val["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(0.0);
    let streams = val["streams"].as_array();
    let has_video = streams
        .map(|arr| {
            arr.iter()
                .any(|s| s["codec_type"].as_str() == Some("video"))
        })
        .unwrap_or(false);
    if !has_video {
        return Err(AppError::BadRequest(
            "uploaded file contains no video stream".into(),
        ));
    }
    let has_audio = streams
        .map(|arr| {
            arr.iter()
                .any(|s| s["codec_type"].as_str() == Some("audio"))
        })
        .unwrap_or(false);
    Ok((duration, has_audio))
}

/// 根据播放策略、硬件加速方式与是否启用全链路 VAAPI 硬解推导 `DecodeMode`（ADR-0007 §1）。
fn compute_decode_mode(
    mode: PlaybackMethod,
    accel: AccelerationMethod,
    full_hw: bool,
) -> smp_core::DecodeMode {
    if mode == PlaybackMethod::Remux {
        return smp_core::DecodeMode::RemuxCopy;
    }
    match accel {
        AccelerationMethod::Vaapi if full_hw => smp_core::DecodeMode::FullHw,
        AccelerationMethod::Vaapi | AccelerationMethod::Qsv | AccelerationMethod::Nvenc => {
            smp_core::DecodeMode::HybridCpuDecode
        }
        AccelerationMethod::Software | AccelerationMethod::None => smp_core::DecodeMode::Software,
    }
}

/// 校验转码器接受的 HTTP 源地址与请求头：
/// 仅允许访问主服务内网桥接路径 `/api/v1/internal/sessions/<uuid>/raw`，
/// 且仅允许携带 `X-Bridge-Token` 或 `X-Internal-Token`，严禁上游媒体服务器 URL/凭据进入 FFmpeg argv。
fn validate_transcoder_bridge_source(
    source_url: &str,
    source_headers: &[(String, String)],
) -> AppResult<()> {
    let url = validate_server_url(source_url)?;
    let path = url.path();
    let sid_part = path
        .strip_prefix("/api/v1/internal/sessions/")
        .and_then(|s| s.strip_suffix("/raw"))
        .ok_or_else(|| {
            AppError::SecurityViolation(
                "transcoder only accepts internal session bridge URLs (/api/v1/internal/sessions/<uuid>/raw)".into(),
            )
        })?;
    if Uuid::parse_str(sid_part).is_err() {
        return Err(AppError::SecurityViolation(
            "internal session bridge URL contains invalid session UUID".into(),
        ));
    }

    for (k, _) in source_headers {
        let lower = k.trim().to_ascii_lowercase();
        if lower != "x-bridge-token" && lower != "x-internal-token" {
            return Err(AppError::SecurityViolation(format!(
                "disallowed header '{k}' in transcoder source request; only X-Bridge-Token / X-Internal-Token are permitted"
            )));
        }
    }
    Ok(())
}

fn sanitize_single_subtitle_filename(name: &str) -> AppResult<String> {
    if name.is_empty()
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        || !(name.ends_with(".vtt")
            || name.ends_with(".ass")
            || name.ends_with(".ssa")
            || name.ends_with(".srt"))
    {
        return Err(AppError::SecurityViolation(format!(
            "invalid cached subtitle filename '{name}'"
        )));
    }
    Ok(name.to_string())
}

fn sanitize_single_filename(name: &str, expected_ext: &str) -> AppResult<String> {
    if name.is_empty()
        || name.contains("..")
        || name.contains('/')
        || name.contains('\\')
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        || !name.ends_with(&format!(".{expected_ext}"))
    {
        return Err(AppError::SecurityViolation(format!(
            "invalid studio filename '{name}'"
        )));
    }
    Ok(name.to_string())
}

fn resolve_safe_fframes_rel(fframes_dir: &Path, rel: &str) -> AppResult<PathBuf> {
    if rel.is_empty() || rel.contains("..") || rel.contains('\\') || rel.starts_with('/') {
        return Err(AppError::SecurityViolation(
            "invalid studio relative path".into(),
        ));
    }
    let mut path = fframes_dir.to_path_buf();
    for seg in rel.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || !seg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        {
            return Err(AppError::SecurityViolation(
                "invalid studio path segment".into(),
            ));
        }
        path.push(seg);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_path_sanitizers_block_traversal() {
        let base = PathBuf::from("/app/cache/transcode/fframes");
        assert!(resolve_safe_fframes_rel(&base, "_uploads/test-123.mp4").is_ok());
        assert!(resolve_safe_fframes_rel(&base, "../secret.key").is_err());
        assert!(resolve_safe_fframes_rel(&base, "/etc/passwd").is_err());
        assert!(sanitize_single_filename("upload-123.mp4", "mp4").is_ok());
        assert!(sanitize_single_filename("upload-123.sh", "mp4").is_err());
        assert!(sanitize_single_filename("../evil.mp4", "mp4").is_err());
    }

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

    #[test]
    fn transcoder_bridge_validator_blocks_upstream_urls_and_credentials() {
        let sid = Uuid::new_v4();
        let valid_url =
            format!("http://smart-media-player:8080/api/v1/internal/sessions/{sid}/raw");
        assert!(validate_transcoder_bridge_source(
            &valid_url,
            &[("X-Bridge-Token".into(), "abc".into())]
        )
        .is_ok());

        // 拒绝直接传上游 Emby/Plex/WebDAV URL
        assert!(validate_transcoder_bridge_source(
            "http://192.168.9.100:8096/Videos/1/Subtitles/2/Stream.srt",
            &[]
        )
        .is_err());

        // 拒绝在桥接请求中夹带上游认证头
        assert!(validate_transcoder_bridge_source(
            &valid_url,
            &[("X-Plex-Token".into(), "secret".into())]
        )
        .is_err());
        assert!(validate_transcoder_bridge_source(
            &valid_url,
            &[("Authorization".into(), "Basic dXNlcjpwYXNz".into())]
        )
        .is_err());
    }

    #[test]
    fn compute_decode_mode_covers_all_four_variants() {
        assert_eq!(
            compute_decode_mode(PlaybackMethod::Remux, AccelerationMethod::None, false),
            smp_core::DecodeMode::RemuxCopy
        );
        assert_eq!(
            compute_decode_mode(PlaybackMethod::Transcode, AccelerationMethod::Vaapi, true),
            smp_core::DecodeMode::FullHw
        );
        assert_eq!(
            compute_decode_mode(PlaybackMethod::Transcode, AccelerationMethod::Vaapi, false),
            smp_core::DecodeMode::HybridCpuDecode
        );
        assert_eq!(
            compute_decode_mode(PlaybackMethod::Transcode, AccelerationMethod::Qsv, false),
            smp_core::DecodeMode::HybridCpuDecode
        );
        assert_eq!(
            compute_decode_mode(
                PlaybackMethod::Transcode,
                AccelerationMethod::Software,
                false
            ),
            smp_core::DecodeMode::Software
        );
    }
}
