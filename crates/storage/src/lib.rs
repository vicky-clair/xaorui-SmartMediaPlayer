//! SQLite 持久化存储层（基于 SQLx 版本化迁移与 AES-256-GCM 凭据密文存储）。

use chrono::{DateTime, Utc};
use smp_core::{
    AppError, AppResult, AppSettings, MediaServer, MediaServerType, SecretVault, ServerConnection,
    TranscodeJob, TranscodeStatus,
};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    Row, SqlitePool,
};
use std::path::Path;
use std::str::FromStr;
use uuid::Uuid;

/// 应用数据访问封装：负责媒体服务器配置、全局设置、转码任务记录与播放历史。
#[derive(Clone)]
pub struct Storage {
    pool: SqlitePool,
    vault: SecretVault,
}

#[derive(Debug, Clone)]
pub struct PlaybackHistoryEntry {
    pub session_id: String,
    pub server_id: Uuid,
    pub external_item_id: String,
    pub title: String,
    pub method: String,
    pub reason: String,
    pub position_secs: f64,
    pub duration_secs: Option<f64>,
    pub updated_at: DateTime<Utc>,
}

impl Storage {
    /// 连接或创建持久化 SQLite 数据库，开启 WAL 日志模式并自动执行版本迁移。
    pub async fn connect(db_path: &Path, vault: SecretVault) -> AppResult<Self> {
        if let Some(parent) = db_path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Storage(format!("failed to create db directory: {e}")))?;
        }
        let db_url = format!("sqlite://{}", db_path.to_string_lossy().replace('\\', "/"));
        let opts = SqliteConnectOptions::from_str(&db_url)
            .map_err(|e| AppError::Storage(format!("invalid sqlite url: {e}")))?
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal);

        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Storage(format!("failed to connect sqlite: {e}")))?;

        let storage = Self { pool, vault };
        storage.migrate().await?;
        storage.verify_vault_key().await?;
        Ok(storage)
    }

    pub async fn connect_in_memory(vault: SecretVault) -> AppResult<Self> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(|e| AppError::Storage(e.to_string()))?;
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        let storage = Self { pool, vault };
        storage.migrate().await?;
        storage.verify_vault_key().await?;
        Ok(storage)
    }

    /// 启动期主密钥一致性校验（GFR-013 / ADR-0006 §4 方案 A）：
    /// 若 `media_servers` 已存在记录，使用当前 `SecretVault` 对首条密文执行 AES-256-GCM 试解密；
    /// 解密失败立即阻断启动并提示恢复原 `config/secret.key` 或 `SMP_MASTER_KEY`；0 行空库不误锁。
    pub async fn verify_vault_key(&self) -> AppResult<()> {
        let row = sqlx::query(
            "SELECT encrypted_token FROM media_servers ORDER BY created_at ASC LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| {
            AppError::Storage(format!("failed querying media_servers for key check: {e}"))
        })?;

        if let Some(row) = row {
            let enc: String = row.get("encrypted_token");
            self.vault.decrypt(&enc).map_err(|_| {
                AppError::Storage(
                    "master key mismatch: cannot decrypt existing media_servers credentials; \
                     restore original config/secret.key or SMP_MASTER_KEY before starting"
                        .into(),
                )
            })?;
        }
        Ok(())
    }

    pub async fn migrate(&self) -> AppResult<()> {
        sqlx::migrate!("./migrations")
            .run(&self.pool)
            .await
            .map_err(|e| AppError::Storage(format!("migration failed: {e}")))
    }

    pub async fn upsert_server(&self, conn: &ServerConnection) -> AppResult<MediaServer> {
        let encrypted_token = self.vault.encrypt(&conn.access_token)?;
        let now = Utc::now();
        let created = conn.server.created_at.to_rfc3339();
        let updated = now.to_rfc3339();

        sqlx::query(
            r#"
            INSERT INTO media_servers (
                id, name, server_type, base_url, external_server_id, server_version,
                user_id, username, encrypted_token, client_id, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                base_url = excluded.base_url,
                external_server_id = excluded.external_server_id,
                server_version = excluded.server_version,
                user_id = excluded.user_id,
                username = excluded.username,
                encrypted_token = excluded.encrypted_token,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(conn.server.id.to_string())
        .bind(&conn.server.name)
        .bind(conn.server.server_type.as_str())
        .bind(&conn.server.base_url)
        .bind(&conn.server.external_server_id)
        .bind(&conn.server.server_version)
        .bind(&conn.server.user_id)
        .bind(&conn.server.username)
        .bind(&encrypted_token)
        .bind(&conn.client_id)
        .bind(&created)
        .bind(&updated)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to save server: {e}")))?;

        let mut saved = conn.server.clone();
        saved.updated_at = now;
        Ok(saved)
    }

    pub async fn list_servers(&self) -> AppResult<Vec<MediaServer>> {
        let rows = sqlx::query(
            r#"
            SELECT id, name, server_type, base_url, external_server_id, server_version,
                   user_id, username, created_at, updated_at
            FROM media_servers
            ORDER BY created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to list servers: {e}")))?;

        rows.into_iter().map(row_to_server).collect()
    }

    pub async fn get_server_connection(&self, id: Uuid) -> AppResult<ServerConnection> {
        let row = sqlx::query(
            r#"
            SELECT id, name, server_type, base_url, external_server_id, server_version,
                   user_id, username, encrypted_token, client_id, created_at, updated_at
            FROM media_servers
            WHERE id = ?1
            "#,
        )
        .bind(id.to_string())
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to fetch server: {e}")))?
        .ok_or_else(|| AppError::NotFound(format!("media server {id} not found")))?;

        let encrypted_token: String = row.get("encrypted_token");
        let client_id: String = row.get("client_id");
        let access_token = self.vault.decrypt(&encrypted_token)?;
        let server = row_to_server(row)?;

        Ok(ServerConnection {
            server,
            access_token,
            client_id,
        })
    }

    pub async fn delete_server(&self, id: Uuid) -> AppResult<()> {
        let res = sqlx::query("DELETE FROM media_servers WHERE id = ?1")
            .bind(id.to_string())
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(format!("failed to delete server: {e}")))?;
        if res.rows_affected() == 0 {
            return Err(AppError::NotFound(format!("media server {id} not found")));
        }
        Ok(())
    }

    pub async fn get_settings(&self) -> AppResult<AppSettings> {
        let row = sqlx::query("SELECT value_json FROM app_settings WHERE key = 'app_settings'")
            .fetch_optional(&self.pool)
            .await
            .map_err(|e| AppError::Storage(format!("failed to load settings: {e}")))?;

        match row {
            Some(r) => {
                let raw: String = r.get("value_json");
                serde_json::from_str(&raw)
                    .map_err(|e| AppError::Storage(format!("invalid settings json: {e}")))
            }
            None => Ok(AppSettings::default()),
        }
    }

    pub async fn save_settings(&self, settings: &AppSettings) -> AppResult<AppSettings> {
        let raw = serde_json::to_string(settings)
            .map_err(|e| AppError::Internal(format!("serialize settings failed: {e}")))?;
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            INSERT INTO app_settings (key, value_json, updated_at)
            VALUES ('app_settings', ?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at
            "#,
        )
        .bind(&raw)
        .bind(&now)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to save settings: {e}")))?;
        Ok(settings.clone())
    }

    pub async fn upsert_transcode_job(&self, job: &TranscodeJob) -> AppResult<()> {
        let target_json =
            serde_json::to_string(&job.target).map_err(|e| AppError::Internal(e.to_string()))?;
        let status_str = serde_json::to_value(job.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "preparing".to_string());
        let accel_str = serde_json::to_value(job.active_acceleration)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "none".to_string());
        let decode_mode_str = serde_json::to_value(job.decode_mode)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "software".to_string());

        sqlx::query(
            r#"
            INSERT INTO transcode_jobs (
                job_id, session_id, source_ref, target_json, status, active_acceleration,
                decode_mode, fallback_used, progress_percent, pid, exit_code, error_details,
                output_dir, started_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
            ON CONFLICT(job_id) DO UPDATE SET
                status = excluded.status,
                active_acceleration = excluded.active_acceleration,
                decode_mode = excluded.decode_mode,
                fallback_used = excluded.fallback_used,
                progress_percent = excluded.progress_percent,
                pid = excluded.pid,
                exit_code = excluded.exit_code,
                error_details = excluded.error_details,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(job.job_id.to_string())
        .bind(job.session_id.to_string())
        .bind(&job.source_ref)
        .bind(&target_json)
        .bind(&status_str)
        .bind(&accel_str)
        .bind(&decode_mode_str)
        .bind(if job.fallback_used { 1i64 } else { 0i64 })
        .bind(job.progress_percent.map(f64::from))
        .bind(job.pid.map(i64::from))
        .bind(job.exit_code.map(i64::from))
        .bind(&job.error_details)
        .bind(&job.output_dir)
        .bind(job.started_at.to_rfc3339())
        .bind(job.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to save transcode job: {e}")))?;
        Ok(())
    }

    /// 服务启动时将上次进程退出/重启前遗留的 `preparing`/`running` 转码审计记录归档为 `expired`，
    /// 避免历史记录永久停留在运行中（不影响任何已完成/已取消/已失败的历史记录）。
    pub async fn expire_stale_transcode_jobs(&self) -> AppResult<u64> {
        let now = Utc::now().to_rfc3339();
        let res = sqlx::query(
            r#"
            UPDATE transcode_jobs
            SET status = 'expired',
                error_details = COALESCE(
                    NULLIF(error_details, ''),
                    'archived on server startup after previous process restart'
                ),
                updated_at = ?1
            WHERE status IN ('preparing', 'running')
            "#,
        )
        .bind(&now)
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to expire stale transcode jobs: {e}")))?;
        Ok(res.rows_affected())
    }

    pub async fn record_playback_history(&self, entry: &PlaybackHistoryEntry) -> AppResult<()> {
        sqlx::query(
            r#"
            INSERT INTO playback_history (
                session_id, server_id, external_item_id, title, method, reason,
                position_secs, duration_secs, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(server_id, external_item_id) DO UPDATE SET
                session_id = excluded.session_id,
                title = excluded.title,
                method = excluded.method,
                reason = excluded.reason,
                position_secs = excluded.position_secs,
                duration_secs = excluded.duration_secs,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&entry.session_id)
        .bind(entry.server_id.to_string())
        .bind(&entry.external_item_id)
        .bind(&entry.title)
        .bind(&entry.method)
        .bind(&entry.reason)
        .bind(entry.position_secs)
        .bind(entry.duration_secs)
        .bind(entry.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to record playback history: {e}")))?;
        Ok(())
    }

    pub async fn list_recent_history(&self, limit: i64) -> AppResult<Vec<PlaybackHistoryEntry>> {
        let rows = sqlx::query(
            r#"
            SELECT session_id, server_id, external_item_id, title, method, reason,
                   position_secs, duration_secs, updated_at
            FROM playback_history
            ORDER BY updated_at DESC
            LIMIT ?1
            "#,
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Storage(format!("failed to fetch playback history: {e}")))?;

        let mut out = Vec::with_capacity(rows.len());
        for r in rows {
            let server_id_str: String = r.get("server_id");
            let updated_str: String = r.get("updated_at");
            out.push(PlaybackHistoryEntry {
                session_id: r.get("session_id"),
                server_id: Uuid::parse_str(&server_id_str)
                    .map_err(|e| AppError::Storage(e.to_string()))?,
                external_item_id: r.get("external_item_id"),
                title: r.get("title"),
                method: r.get("method"),
                reason: r.get("reason"),
                position_secs: r.get("position_secs"),
                duration_secs: r.get("duration_secs"),
                updated_at: DateTime::parse_from_rfc3339(&updated_str)
                    .map(|dt| dt.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now()),
            });
        }
        Ok(out)
    }

    pub async fn health_check(&self) -> AppResult<()> {
        sqlx::query("SELECT 1")
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Storage(format!("sqlite healthcheck failed: {e}")))?;
        Ok(())
    }
}

fn row_to_server(row: sqlx::sqlite::SqliteRow) -> AppResult<MediaServer> {
    let id_str: String = row.get("id");
    let server_type_str: String = row.get("server_type");
    let created_str: String = row.get("created_at");
    let updated_str: String = row.get("updated_at");

    let server_type = match server_type_str.as_str() {
        "emby" => MediaServerType::Emby,
        "plex" => MediaServerType::Plex,
        "jellyfin" => MediaServerType::Jellyfin,
        "webdav" => MediaServerType::WebDav,
        "samba" => MediaServerType::Samba,
        other => {
            return Err(AppError::Storage(format!(
                "unknown server_type '{other}' in sqlite"
            )))
        }
    };

    Ok(MediaServer {
        id: Uuid::parse_str(&id_str).map_err(|e| AppError::Storage(e.to_string()))?,
        name: row.get("name"),
        server_type,
        base_url: row.get("base_url"),
        external_server_id: row.get("external_server_id"),
        server_version: row.get("server_version"),
        user_id: row.get("user_id"),
        username: row.get("username"),
        created_at: DateTime::parse_from_rfc3339(&created_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
        updated_at: DateTime::parse_from_rfc3339(&updated_str)
            .map(|dt| dt.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

pub fn transcode_status_is_terminal(status: TranscodeStatus) -> bool {
    matches!(
        status,
        TranscodeStatus::Completed
            | TranscodeStatus::Failed
            | TranscodeStatus::Cancelled
            | TranscodeStatus::Expired
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn storage_migrations_and_encrypted_server_crud() {
        let vault = SecretVault::from_raw_key(b"unit-test-secret-key");
        let storage = Storage::connect_in_memory(vault).await.unwrap();
        storage.health_check().await.unwrap();

        let id = Uuid::new_v4();
        let now = Utc::now();
        let conn = ServerConnection {
            server: MediaServer {
                id,
                name: "Home Emby".into(),
                server_type: MediaServerType::Emby,
                base_url: "http://192.168.9.165:8077".into(),
                external_server_id: Some("emby-srv-1".into()),
                server_version: Some("4.10.2.0".into()),
                user_id: Some("u1".into()),
                username: Some("alice".into()),
                created_at: now,
                updated_at: now,
            },
            access_token: "my-secret-emby-token".into(),
            client_id: "smp-client-1".into(),
        };

        storage.upsert_server(&conn).await.unwrap();
        let listed = storage.list_servers().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Home Emby");

        let loaded = storage.get_server_connection(id).await.unwrap();
        assert_eq!(loaded.access_token, "my-secret-emby-token");

        let mut settings = storage.get_settings().await.unwrap();
        settings.max_transcode_height = 720;
        storage.save_settings(&settings).await.unwrap();
        assert_eq!(
            storage.get_settings().await.unwrap().max_transcode_height,
            720
        );

        storage.delete_server(id).await.unwrap();
        assert!(storage.list_servers().await.unwrap().is_empty());

        // Verify Jellyfin server type migration (ADR-0002)
        let jf_id = Uuid::new_v4();
        let jf_conn = ServerConnection {
            server: MediaServer {
                id: jf_id,
                name: "Home Jellyfin".into(),
                server_type: MediaServerType::Jellyfin,
                base_url: "http://192.168.9.165:8096".into(),
                external_server_id: Some("jf-srv-1".into()),
                server_version: Some("10.10.3".into()),
                user_id: Some("jf-u1".into()),
                username: Some("bob".into()),
                created_at: now,
                updated_at: now,
            },
            access_token: "my-secret-jf-token".into(),
            client_id: "smp-client-2".into(),
        };
        storage.upsert_server(&jf_conn).await.unwrap();
        let jf_loaded = storage.get_server_connection(jf_id).await.unwrap();
        assert_eq!(jf_loaded.server.server_type, MediaServerType::Jellyfin);
        assert_eq!(jf_loaded.access_token, "my-secret-jf-token");

        // 验证 WebDAV 与 Samba 服务器类型迁移 (ADR-0003)
        for (stype, url) in [
            (MediaServerType::WebDav, "http://192.168.9.165:5244/dav"),
            (MediaServerType::Samba, "smb://192.168.9.165/Movies"),
        ] {
            let sid = Uuid::new_v4();
            let sconn = ServerConnection {
                server: MediaServer {
                    id: sid,
                    name: format!("Test {stype:?}"),
                    server_type: stype,
                    base_url: url.into(),
                    external_server_id: None,
                    server_version: None,
                    user_id: None,
                    username: Some("nas".into()),
                    created_at: now,
                    updated_at: now,
                },
                access_token: "{\"username\":\"nas\",\"password\":\"pw\"}".into(),
                client_id: "smp-client-3".into(),
            };
            storage.upsert_server(&sconn).await.unwrap();
            let loaded = storage.get_server_connection(sid).await.unwrap();
            assert_eq!(loaded.server.server_type, stype);
        }
    }

    #[tokio::test]
    async fn verify_vault_key_blocks_mismatch_and_allows_empty_db() {
        let dir = std::env::temp_dir().join(format!("smp-storage-key-{}", Uuid::new_v4()));
        let db_path = dir.join("test.db");

        // 1. 0 行空库更换密钥不会误锁
        let s1 = Storage::connect(&db_path, SecretVault::from_raw_key(b"key-one"))
            .await
            .unwrap();
        drop(s1);
        let s2 = Storage::connect(&db_path, SecretVault::from_raw_key(b"key-two"))
            .await
            .unwrap();

        // 2. 写入一条加密服务器凭据后，以相同密钥重连成功，以错误密钥重连必须失败
        let now = Utc::now();
        let conn = ServerConnection {
            server: MediaServer {
                id: Uuid::new_v4(),
                name: "Test Emby".into(),
                server_type: MediaServerType::Emby,
                base_url: "http://192.168.1.10:8096".into(),
                external_server_id: Some("e1".into()),
                server_version: Some("4.10".into()),
                user_id: Some("u1".into()),
                username: Some("alice".into()),
                created_at: now,
                updated_at: now,
            },
            access_token: "secret-emby-tok".into(),
            client_id: "cid-1".into(),
        };
        s2.upsert_server(&conn).await.unwrap();
        drop(s2);

        assert!(
            Storage::connect(&db_path, SecretVault::from_raw_key(b"key-two"))
                .await
                .is_ok()
        );
        let mismatch = Storage::connect(&db_path, SecretVault::from_raw_key(b"wrong-key")).await;
        assert!(
            mismatch.is_err(),
            "connecting with a wrong master key must fail fast"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn migration_0004_persists_decode_mode_on_transcode_jobs() {
        let storage = Storage::connect_in_memory(SecretVault::from_raw_key(b"test-0004"))
            .await
            .unwrap();
        let now = Utc::now();
        let job = TranscodeJob {
            job_id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            source_ref: "http://smart-media-player:8080/api/v1/internal/sessions/x/raw".into(),
            target: smp_core::TranscodeTargetConfig {
                mode: smp_core::PlaybackMethod::Transcode,
                video_codec: Some("h264".into()),
                audio_codec: Some("aac".into()),
                max_height: Some(1080),
                video_bitrate_kbps: Some(12000),
                audio_stream_index: Some(0),
                subtitle_stream_index: None,
                burn_in_subtitle: false,
                start_time_secs: 0.0,
                preferred_acceleration: smp_core::AccelerationMethod::Vaapi,
                allow_software_fallback: true,
            },
            status: TranscodeStatus::Running,
            active_acceleration: smp_core::AccelerationMethod::Vaapi,
            decode_mode: smp_core::DecodeMode::HybridCpuDecode,
            fallback_used: false,
            progress_percent: Some(12.5),
            pid: Some(1234),
            exit_code: None,
            error_details: None,
            output_dir: "/tmp/job".into(),
            started_at: now,
            updated_at: now,
        };
        storage.upsert_transcode_job(&job).await.unwrap();
        let row = sqlx::query("SELECT decode_mode, status FROM transcode_jobs WHERE job_id = ?1")
            .bind(job.job_id.to_string())
            .fetch_one(&storage.pool)
            .await
            .unwrap();
        let dm: String = row.get("decode_mode");
        let st: String = row.get("status");
        assert_eq!(dm, "hybrid_cpu_decode");
        assert_eq!(st, "running");

        // 启动时归档上次重启遗留的 running/preparing 记录为 expired，已完成/取消记录保持不变
        let mut completed_job = job.clone();
        completed_job.job_id = Uuid::new_v4();
        completed_job.status = TranscodeStatus::Completed;
        storage.upsert_transcode_job(&completed_job).await.unwrap();

        let expired_count = storage.expire_stale_transcode_jobs().await.unwrap();
        assert_eq!(expired_count, 1);

        let st_after: String =
            sqlx::query_scalar("SELECT status FROM transcode_jobs WHERE job_id = ?1")
                .bind(job.job_id.to_string())
                .fetch_one(&storage.pool)
                .await
                .unwrap();
        assert_eq!(st_after, "expired");

        let st_completed: String =
            sqlx::query_scalar("SELECT status FROM transcode_jobs WHERE job_id = ?1")
                .bind(completed_job.job_id.to_string())
                .fetch_one(&storage.pool)
                .await
                .unwrap();
        assert_eq!(st_completed, "completed");

        // 幂等性：再次执行影响行数为 0
        assert_eq!(storage.expire_stale_transcode_jobs().await.unwrap(), 0);
    }
}
