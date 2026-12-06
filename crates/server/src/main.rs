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

    let bind_addr =
        std::env::var("SMP_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
    let data_dir =
        PathBuf::from(std::env::var("SMP_DATA_DIR").unwrap_or_else(|_| "/app/data".to_string()));
    let config_dir = PathBuf::from(
        std::env::var("SMP_CONFIG_DIR").unwrap_or_else(|_| "/app/config".to_string()),
    );
    let static_dir = PathBuf::from(
        std::env::var("SMP_STATIC_DIR").unwrap_or_else(|_| "/app/web".to_string()),
    );
    let transcoder_url = std::env::var("SMP_TRANSCODER_URL")
        .unwrap_or_else(|_| "http://smart-media-transcoder:8081".to_string());
    let internal_token = std::env::var("SMP_INTERNAL_TOKEN").unwrap_or_else(|_| {
        tracing::warn!("SMP_INTERNAL_TOKEN not set; using default internal dev token");
        "smp-dev-internal-token".to_string()
    });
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
    let transcoder = TranscoderClient::new(transcoder_url.clone(), internal_token)?;
    let fframes = FframesExtension::new(fframes_bin, fframes_media_dir, fframes_clips_dir);

    let state = AppState::new(storage, transcoder, fframes)?;
    let router = build_app_router(state, Some(static_dir.clone()));

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    info!(
        bind = %bind_addr,
        transcoder = %transcoder_url,
        static_dir = %static_dir.display(),
        "smart-media-player listening"
    );
    axum::serve(listener, router).await?;
    Ok(())
}

async fn load_or_create_master_key(config_dir: &Path) -> anyhow::Result<Vec<u8>> {
    if let Ok(env_key) = std::env::var("SMP_MASTER_KEY") {
        if !env_key.trim().is_empty() {
            return Ok(env_key.into_bytes());
        }
    }

    tokio::fs::create_dir_all(config_dir).await?;
    let key_path = config_dir.join("secret.key");
    if key_path.exists() {
        let content = tokio::fs::read(&key_path).await?;
        if !content.is_empty() {
            return Ok(content);
        }
    }

    let mut random_bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut random_bytes);
    let hex_key = hex::encode(random_bytes);
    tokio::fs::write(&key_path, hex_key.as_bytes()).await?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        let _ = std::fs::set_permissions(&key_path, perms);
    }

    info!("Generated persistent encryption key at config/secret.key");
    Ok(hex_key.into_bytes())
}
