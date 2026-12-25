//! SmartMediaPlayer 主服务进程入口（Axum Web 服务 + API 网关）。

use rand::RngCore;
use smp_core::SecretVault;
use smp_server::{
    fframes_ext::FframesExtension, routes::build_app_router, state::AppState,
    transcoder_client::TranscoderClient,
};
use smp_storage::Storage;
use std::path::{Path, PathBuf};
use tracing::info;
use tracing_subscriber::{fmt, EnvFilter};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let bind_addr = std::env::var("SMP_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let data_dir =
        PathBuf::from(std::env::var("SMP_DATA_DIR").unwrap_or_else(|_| "/app/data".to_string()));
    let config_dir = PathBuf::from(
        std::env::var("SMP_CONFIG_DIR").unwrap_or_else(|_| "/app/config".to_string()),
    );
    let static_dir =
        PathBuf::from(std::env::var("SMP_STATIC_DIR").unwrap_or_else(|_| "/app/web".to_string()));
    let transcoder_url = std::env::var("SMP_TRANSCODER_URL")
        .unwrap_or_else(|_| "http://smart-media-transcoder:8081".to_string());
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
    let fframes_bin = std::env::var("SMP_FFRAMES_BIN")
        .ok()
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from("/app/extensions/fframes-studio")));
    let fframes_media_dir = std::env::var("SMP_FFRAMES_MEDIA_DIR")
        .ok()
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from("/app/extensions/media")));
    let fframes_clips_dir = PathBuf::from(
        std::env::var("SMP_FFRAMES_CLIPS_DIR")
            .unwrap_or_else(|_| "/app/cache/transcode/fframes".to_string()),
    );

    let master_key = load_or_create_master_key(&config_dir).await?;
    let vault = SecretVault::from_raw_key(&master_key);

    let db_path = data_dir.join("smart_media_player.db");
    let storage = Storage::connect(&db_path, vault).await?;
    let transcoder = TranscoderClient::new(transcoder_url.clone(), internal_token.clone())?;
    let fframes = FframesExtension::new(fframes_bin, fframes_media_dir, fframes_clips_dir);

    let state = AppState::with_config(
        storage,
        transcoder,
        fframes,
        smp_server::file_manager::FileManager::from_env(),
        internal_token,
    )?;
    // 启动期归档上次重启/退出前遗留的 preparing/running 转码审计记录为 expired
    match state.storage.expire_stale_transcode_jobs().await {
        Ok(n) if n > 0 => info!(
            archived_jobs = n,
            "archived stale transcode jobs to expired on startup"
        ),
        Ok(_) => {}
        Err(err) => {
            tracing::warn!(error = %err, "failed to archive stale transcode jobs on startup")
        }
    }
    // 启动期清扫影院工坊遗留的 _uploads 临时残片（GFR-009）
    state.fframes.sweep_stale_uploads().await;
    let router = build_app_router(state, Some(static_dir.clone()));

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    info!(
        bind = %bind_addr,
        transcoder = %transcoder_url,
        static_dir = %static_dir.display(),
        "smart-media-player listening"
    );
    // 必须启用 into_make_service_with_connect_info，确保生产请求携带真实 ConnectInfo<SocketAddr>（GFR-005）
    // 监听 SIGTERM/SIGINT 优雅停机，保障 docker stop 触发资源清理与 SQLite 刷盘（CQR-022）
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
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
    info!("smart-media-player received shutdown signal, draining connections...");
}

async fn load_or_create_master_key(config_dir: &Path) -> anyhow::Result<Vec<u8>> {
    use tokio::io::AsyncWriteExt;

    if let Ok(env_key) = std::env::var("SMP_MASTER_KEY") {
        if !env_key.trim().is_empty() {
            return Ok(env_key.into_bytes());
        }
    }

    tokio::fs::create_dir_all(config_dir).await?;
    let key_path = config_dir.join("secret.key");
    if tokio::fs::try_exists(&key_path).await? {
        let content = tokio::fs::read(&key_path).await?;
        if content.is_empty() {
            anyhow::bail!(
                "config/secret.key exists but is empty (0 bytes); remove it to generate a new key or restore your backup"
            );
        }
        return Ok(content);
    }

    let mut random_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut random_bytes);
    let hex_key = hex::encode(random_bytes);

    let mut opts = tokio::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        opts.mode(0o600);
    }
    let mut file = opts.open(&key_path).await?;
    file.write_all(hex_key.as_bytes()).await?;
    file.sync_all().await?;

    info!("Generated persistent 0600 encryption key at config/secret.key");
    Ok(hex_key.into_bytes())
}
