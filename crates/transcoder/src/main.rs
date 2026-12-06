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
    let internal_token = std::env::var("SMP_INTERNAL_TOKEN").unwrap_or_else(|_| {
        tracing::warn!("SMP_INTERNAL_TOKEN not set; using default internal dev token");
        "smp-dev-internal-token".to_string()
    });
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
    let router = build_router(TranscoderApiState {
        manager,
        internal_token,
    });

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    info!(bind = %bind_addr, "smart-media-transcoder listening on internal network");
    axum::serve(listener, router).await?;
    Ok(())
}
