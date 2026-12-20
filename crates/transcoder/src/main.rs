//! 独立转码容器进程入口（smart-media-transcoder）。

use smp_transcoder::api::{build_router, TranscoderApiState};
use smp_transcoder::manager::{TranscodeManager, TranscoderConfig};
use std::path::PathBuf;
use tracing::info;
use tracing_subscriber::{fmt, EnvFilter};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let bind_addr =
        std::env::var("SMP_TRANSCODER_BIND").unwrap_or_else(|_| "0.0.0.0:8081".to_string());
    let transcode_dir = PathBuf::from(
        std::env::var("SMP_TRANSCODE_DIR").unwrap_or_else(|_| "/app/cache/transcode".to_string()),
    );
    let allow_dev_token = std::env::var("SMP_ALLOW_DEV_TOKEN")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true"));
    let raw_internal_token = std::env::var("SMP_INTERNAL_TOKEN").ok();
    let internal_token =
        smp_core::validate_internal_token(raw_internal_token.as_deref(), allow_dev_token)?;
    if allow_dev_token {
        tracing::warn!(
            "SMP_ALLOW_DEV_TOKEN is enabled; skipping strict SMP_INTERNAL_TOKEN validation (development only)"
        );
    }
    let max_concurrent_jobs = std::env::var("SMP_MAX_CONCURRENT_JOBS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2);
    let max_output_height = std::env::var("SMP_MAX_OUTPUT_HEIGHT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2160);
    let max_video_bitrate_kbps = std::env::var("SMP_MAX_VIDEO_BITRATE_KBPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(25000);

    let config = TranscoderConfig {
        transcode_dir,
        max_concurrent_jobs,
        max_output_height,
        max_video_bitrate_kbps,
        ..Default::default()
    };

    let manager = TranscodeManager::new(config).await?;
    let shutdown_manager = manager.clone();
    let router = build_router(TranscoderApiState {
        manager,
        internal_token,
    });

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    info!(bind = %bind_addr, "smart-media-transcoder listening on internal network");
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    // 优雅退出时主动取消所有活跃转码任务，触发 FFmpeg 进程终止与临时分片回收（CQR-022）
    for job in shutdown_manager.list_jobs().await {
        if matches!(
            job.status,
            smp_core::TranscodeStatus::Preparing | smp_core::TranscodeStatus::Running
        ) {
            let _ = shutdown_manager
                .cancel_job(job.job_id, Some(job.session_id))
                .await;
        }
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("smart-media-transcoder received shutdown signal, cancelling active jobs...");
}
