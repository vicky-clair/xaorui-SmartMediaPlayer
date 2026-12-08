//! SmartMediaPlayer HTTP API 路由层（/api/v1/*）与前端静态资源托管入口。
//! 统一封装服务器管理、媒体浏览、播放决策、无凭据流/字幕/图片代理、本地文件管理与可选 fframes 扩展接口。

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::json;
use smp_adapters::{sort_media_items, AuthCredentials, ImageKind, MediaQuery, PlaybackReport};
use smp_core::{
    redact_url, validate_server_url, validate_smb_url, AppError, AppSettings, ErrorResponse,
    MediaServer, MediaServerType, MediaSortBy, PlaybackCapabilities, PlaybackMethod,
    PlaybackSession, ServerConnection, SortOrder, StreamDeliveryType, SubtitleMode,
    SubtitleTrackInfo, TranscodeTargetConfig, UpdateMediaItemMetadata,
};
use smp_playback::{decide_playback, DecisionRequest};
use smp_storage::PlaybackHistoryEntry;
use smp_transcoder::manager::{ExtractSubtitleRequest, RenderStudioClipRequest, StartJobRequest};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::task::JoinSet;
use tokio_util::io::ReaderStream;
use tower_http::{
    cors::{AllowOrigin, CorsLayer},
    services::{ServeDir, ServeFile},
    trace::TraceLayer,
};
use tracing::{info, warn};
use uuid::Uuid;

use crate::fframes_ext::FframesRenderRequest;
use crate::file_manager::{
    content_type_for_path, DeleteEntryRequest, MkdirRequest, MoveRequest, RenameRequest,
};
use crate::state::{ActivePlaybackSession, AppState};

pub fn build_app_router(state: AppState, static_dir: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/servers", get(list_servers).post(create_server))
        .route("/servers/test", post(test_server))
        .route("/servers/plex/pin", post(create_plex_pin))
        .route("/servers/plex/pin/{pin_id}", get(check_plex_pin))
        .route("/servers/{server_id}", delete(delete_server))
        .route("/libraries", get(list_libraries))
        .route("/libraries/refresh", post(refresh_library))
        .route("/media", get(list_media))
        .route(
            "/media/{server_id}/{external_id}",
            get(get_media_detail)
                .patch(update_media_detail)
                .delete(delete_media_item),
        )
        .route(
            "/media/{server_id}/{external_id}/image",
            get(proxy_media_image),
        )
        .route("/files/roots", get(files_list_roots))
        .route("/files/list", get(files_list_dir))
        .route("/files/mkdir", post(files_mkdir))
        .route("/files/rename", post(files_rename))
        .route("/files/move", post(files_move))
        .route("/files/entry", delete(files_delete_entry))
        .route("/files/stream", get(files_stream_entry))
        .route("/playback/sessions", post(create_playback_session))
        .route(
            "/playback/sessions/{session_id}",
            get(get_playback_session).delete(stop_playback_session),
        )
        .route(
            "/playback/sessions/{session_id}/progress",
            post(report_playback_progress),
        )
        .route(
            "/playback/sessions/{session_id}/stream",
            get(proxy_direct_stream),
        )
        .route(
            "/internal/sessions/{session_id}/raw",
            get(internal_raw_session_stream),
        )
        .route(
            "/playback/sessions/{session_id}/hls/{filename}",
            get(proxy_hls_file),
        )
        .route(
            "/playback/sessions/{session_id}/subtitles/{stream_index}",
            get(serve_session_subtitle),
        )
        .route("/playback/history", get(list_playback_history))
        .route("/transcodes", get(list_transcodes))
        .route("/transcodes/{job_id}/cancel", post(cancel_transcode))
        .route("/hardware", get(get_hardware))
        .route("/hardware/refresh", post(refresh_hardware))
        .route("/settings", get(get_settings).put(update_settings))
        .route("/extensions/fframes", get(fframes_status))
        .route("/extensions/fframes/render", post(fframes_render))
        .route(
            "/extensions/fframes/render-upload",
            post(fframes_render_upload).layer(DefaultBodyLimit::max(210 * 1024 * 1024)),
        )
        .route(
            "/extensions/fframes/clips/{filename}",
            get(fframes_serve_clip).delete(fframes_delete_clip),
        )
        .route(
            "/extensions/fframes/assets/{filename}",
            get(fframes_serve_asset),
        );

    // 严格收敛 CORS：禁止 allow_origin(Any)，仅允许显式配置的白名单源与本地 Vite 开发源，
    // 同源部署的前端页面（与后端同域名端口）无需 CORS 放行即可正常调用，彻底阻断跨源恶意网页攻击。
    let allowed_origins = state.allowed_origins.clone();
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin: &HeaderValue, _| {
            let Ok(origin_str) = origin.to_str() else {
                return false;
            };
            let normalized = origin_str.trim_end_matches('/');
            normalized == "http://localhost:5173"
                || normalized == "http://127.0.0.1:5173"
                || allowed_origins.iter().any(|o| o == normalized)
        }))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::RANGE,
            HeaderName::from_static("x-admin-token"),
        ]);

    let protected_api = api.layer(middleware::from_fn_with_state(
        state.clone(),
        optional_admin_auth,
    ));

    let mut router = Router::new()
        .nest("/api/v1", protected_api)
        .with_state(state)
        .layer(cors)
        .layer(TraceLayer::new_for_http());

    if let Some(dir) = static_dir.filter(|d| d.exists()) {
        let index_html = dir.join("index.html");
        let serve = ServeDir::new(&dir).not_found_service(ServeFile::new(index_html));
        router = router.fallback_service(serve);
    }

    router
}

/// 可选管理令牌鉴权中间件（当环境变量 `SMP_ADMIN_TOKEN` 非空时启用）。
/// 放行健康检查与拥有独立内网/会话鉴权的桥接与媒体流端点，对其余 `/api/v1/*` 校验 Bearer / `X-Admin-Token`。
async fn optional_admin_auth(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let Some(ref expected) = state.admin_token else {
        return next.run(req).await;
    };
    let path = req.uri().path();
    let is_exempt = path == "/health"
        || path.starts_with("/internal/")
        || (req.method() == Method::GET
            && (path.ends_with("/stream")
                || path.ends_with("/image")
                || path.contains("/hls/")
                || path.contains("/subtitles/")
                || path.starts_with("/files/stream")
                || path.starts_with("/extensions/fframes/clips/")
                || path.starts_with("/extensions/fframes/assets/")));
    if is_exempt || req.method() == Method::OPTIONS {
        return next.run(req).await;
    }

    let provided = req
        .headers()
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .or_else(|| {
            req.headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
        })
        .unwrap_or("");

    if !constant_time_eq(provided, expected) {
        return err_resp(AppError::Unauthorized(
            "admin authentication required (provide X-Admin-Token or Authorization: Bearer)".into(),
        ));
    }
    next.run(req).await
}

fn err_resp(err: AppError) -> Response {
    let status =
        StatusCode::from_u16(err.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(ErrorResponse::from(&err))).into_response()
}

async fn health(State(state): State<AppState>) -> Response {
    let db_ok = state.storage.health_check().await.is_ok();
    let transcoder_ok = state.transcoder.health_check().await;
    let status = if db_ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (
        status,
        Json(json!({
            "status": if db_ok && transcoder_ok { "ok" } else if db_ok { "degraded" } else { "unhealthy" },
            "database": db_ok,
            "transcoder": transcoder_ok,
            "version": env!("CARGO_PKG_VERSION"),
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct CreateServerPayload {
    name: Option<String>,
    server_type: MediaServerType,
    base_url: String,
    username: Option<String>,
    password: Option<String>,
    api_key: Option<String>,
    access_token: Option<String>,
    client_id: Option<String>,
    domain: Option<String>,
}

fn validate_endpoint_for_type(
    server_type: MediaServerType,
    raw_url: &str,
) -> Result<String, AppError> {
    if server_type == MediaServerType::Samba {
        let _ = validate_smb_url(raw_url)?;
        Ok(raw_url.trim().trim_end_matches('/').to_string())
    } else {
        let u = validate_server_url(raw_url)?;
        Ok(u.as_str().trim_end_matches('/').to_string())
    }
}

async fn list_servers(State(state): State<AppState>) -> Response {
    match state.storage.list_servers().await {
        Ok(servers) => Json(servers).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn test_server(
    State(state): State<AppState>,
    Json(payload): Json<CreateServerPayload>,
) -> Response {
    if !state.auth_rate_limiter.allow().await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse {
                code: "RATE_LIMITED".into(),
                message: "too many server test requests; please wait a moment".into(),
            }),
        )
            .into_response();
    }

    let validated = match validate_endpoint_for_type(payload.server_type, &payload.base_url) {
        Ok(u) => u,
        Err(e) => return err_resp(e),
    };

    let client_id = payload
        .client_id
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("smp-{}", Uuid::new_v4()));

    let adapter = state.adapter_for(payload.server_type);
    let has_creds = payload
        .username
        .as_deref()
        .map(|s| !s.is_empty())
        .unwrap_or(false)
        || payload
            .api_key
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false)
        || payload
            .access_token
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false);

    if has_creds
        || matches!(
            payload.server_type,
            MediaServerType::WebDav | MediaServerType::Samba
        )
    {
        let creds = AuthCredentials {
            username: payload.username,
            password: payload.password,
            api_key: payload.api_key,
            access_token: payload.access_token,
            domain: payload.domain,
        };
        match adapter.authenticate(&validated, &client_id, &creds).await {
            Ok(auth) => Json(json!({
                "reachable": true,
                "authenticated": true,
                "server_info": auth.server_info,
                "user": auth.user,
            }))
            .into_response(),
            Err(e) => err_resp(e),
        }
    } else {
        match adapter.validate_connection(&validated).await {
            Ok(info) => Json(json!({
                "reachable": true,
                "authenticated": false,
                "server_info": info,
            }))
            .into_response(),
            Err(e) => err_resp(e),
        }
    }
}

async fn create_server(
    State(state): State<AppState>,
    Json(payload): Json<CreateServerPayload>,
) -> Response {
    if !state.auth_rate_limiter.allow().await {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorResponse {
                code: "RATE_LIMITED".into(),
                message: "too many authentication attempts; please wait".into(),
            }),
        )
            .into_response();
    }

    let validated = match validate_endpoint_for_type(payload.server_type, &payload.base_url) {
        Ok(u) => u,
        Err(e) => return err_resp(e),
    };

    let client_id = payload
        .client_id
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("smp-{}", Uuid::new_v4()));

    let creds = AuthCredentials {
        username: payload.username,
        password: payload.password,
        api_key: payload.api_key,
        access_token: payload.access_token,
        domain: payload.domain,
    };

    let adapter = state.adapter_for(payload.server_type);
    let auth = match adapter.authenticate(&validated, &client_id, &creds).await {
        Ok(a) => a,
        Err(e) => return err_resp(e),
    };

    let now = Utc::now();
    let display_name = payload
        .name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| auth.server_info.name.clone());

    let conn = ServerConnection {
        server: MediaServer {
            id: Uuid::new_v4(),
            name: display_name,
            server_type: payload.server_type,
            base_url: validated.clone(),
            external_server_id: Some(auth.server_info.external_id),
            server_version: Some(auth.server_info.version),
            user_id: auth.user.as_ref().map(|u| u.external_id.clone()),
            username: auth.user.as_ref().map(|u| u.username.clone()),
            created_at: now,
            updated_at: now,
        },
        access_token: auth.access_token,
        client_id,
    };

    match state.storage.upsert_server(&conn).await {
        Ok(saved) => {
            info!(
                server_id = %saved.id,
                server_type = saved.server_type.as_str(),
                base_url = %redact_url(&saved.base_url),
                "Registered media server"
            );
            (StatusCode::CREATED, Json(saved)).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn create_plex_pin(State(state): State<AppState>) -> Response {
    let client_id = format!("smp-{}", Uuid::new_v4());
    match state.plex.create_pin(&client_id).await {
        Ok(pin) => Json(pin).into_response(),
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct CheckPinQuery {
    client_id: String,
}

async fn check_plex_pin(
    State(state): State<AppState>,
    Path(pin_id): Path<u64>,
    Query(q): Query<CheckPinQuery>,
) -> Response {
    match state.plex.check_pin(pin_id, &q.client_id).await {
        Ok(pin) => Json(pin).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn delete_server(State(state): State<AppState>, Path(server_id): Path<Uuid>) -> Response {
    match state.storage.delete_server(server_id).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct LibrariesQuery {
    server_id: Option<Uuid>,
}

const ITEM_DETAIL_CACHE_TTL: Duration = Duration::from_secs(120);
const HARDWARE_CACHE_TTL: Duration = Duration::from_secs(30);
const MULTI_SERVER_LIB_TIMEOUT: Duration = Duration::from_secs(15);
const MULTI_SERVER_MEDIA_TIMEOUT: Duration = Duration::from_secs(20);
const MULTI_SERVER_SEARCH_TIMEOUT: Duration = Duration::from_secs(30);

async fn get_cached_media_item(
    state: &AppState,
    conn: &ServerConnection,
    external_id: &str,
) -> Result<smp_core::MediaItem, AppError> {
    let key = (conn.server.id, external_id.to_string());
    {
        let guard = state.item_detail_cache.read().await;
        if let Some((ts, item)) = guard.get(&key) {
            if ts.elapsed() < ITEM_DETAIL_CACHE_TTL {
                return Ok(item.clone());
            }
        }
    }
    let adapter = state.adapter_for(conn.server.server_type);
    let item = adapter.get_media_item(conn, external_id).await?;
    {
        let mut guard = state.item_detail_cache.write().await;
        if guard.len() > 256 {
            guard.retain(|_, (ts, _)| ts.elapsed() < ITEM_DETAIL_CACHE_TTL);
        }
        guard.insert(key, (Instant::now(), item.clone()));
    }
    Ok(item)
}

async fn get_cached_hardware_report(
    state: &AppState,
) -> Result<smp_core::HardwareReport, AppError> {
    {
        let guard = state.hardware_cache.read().await;
        if let Some((ts, report)) = guard.as_ref() {
            if ts.elapsed() < HARDWARE_CACHE_TTL {
                return Ok(report.clone());
            }
        }
    }
    let report = state.transcoder.hardware_report().await?;
    {
        let mut guard = state.hardware_cache.write().await;
        *guard = Some((Instant::now(), report.clone()));
    }
    Ok(report)
}

async fn list_libraries(
    State(state): State<AppState>,
    Query(q): Query<LibrariesQuery>,
) -> Response {
    let servers = match state.storage.list_servers().await {
        Ok(s) => s,
        Err(e) => return err_resp(e),
    };

    let target_servers: Vec<MediaServer> = match q.server_id {
        Some(id) => servers.into_iter().filter(|s| s.id == id).collect(),
        None => servers,
    };

    // 并发请求全部已配置媒体服务器的媒体库，并对单个服务器施加独立超时，防止慢源拖垮整体刷新
    let mut set = JoinSet::new();
    for (idx, srv) in target_servers.into_iter().enumerate() {
        let st = state.clone();
        set.spawn(async move {
            let Ok(conn) = st.storage.get_server_connection(srv.id).await else {
                return (idx, Vec::new());
            };
            let adapter = st.adapter_for(srv.server_type);
            match tokio::time::timeout(MULTI_SERVER_LIB_TIMEOUT, adapter.list_libraries(&conn))
                .await
            {
                Ok(Ok(libs)) => (idx, libs),
                Ok(Err(e)) => {
                    warn!(server_id = %srv.id, error = %e, "Failed fetching libraries from server");
                    (idx, Vec::new())
                }
                Err(_) => {
                    warn!(server_id = %srv.id, "Timed out fetching libraries from server");
                    (idx, Vec::new())
                }
            }
        });
    }

    let mut ordered = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok((idx, libs)) = res {
            ordered.push((idx, libs));
        }
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    let mut all_libs = Vec::new();
    for (_, mut libs) in ordered {
        all_libs.append(&mut libs);
    }

    Json(all_libs).into_response()
}

#[derive(Deserialize)]
struct MediaListQuery {
    server_id: Option<Uuid>,
    library_id: Option<String>,
    parent_id: Option<String>,
    search: Option<String>,
    #[serde(default)]
    start_index: u32,
    #[serde(default = "default_limit")]
    limit: u32,
    #[serde(default)]
    resume: bool,
    #[serde(default)]
    latest: bool,
    #[serde(default)]
    folder_mode: bool,
    sort_by: Option<MediaSortBy>,
    sort_order: Option<SortOrder>,
}

fn default_limit() -> u32 {
    48
}

async fn list_media(State(state): State<AppState>, Query(q): Query<MediaListQuery>) -> Response {
    let servers = match state.storage.list_servers().await {
        Ok(s) => s,
        Err(e) => return err_resp(e),
    };

    let selected: Vec<MediaServer> = match q.server_id {
        Some(id) => servers.into_iter().filter(|s| s.id == id).collect(),
        None => servers,
    };

    if selected.is_empty() {
        return Json(json!({ "items": [], "total_count": 0 })).into_response();
    }

    let query = MediaQuery {
        library_id: q.library_id,
        parent_id: q.parent_id,
        search: q.search,
        start_index: q.start_index,
        limit: q.limit,
        resume_only: q.resume,
        latest_only: q.latest,
        folder_mode: q.folder_mode,
        sort_by: q.sort_by,
        sort_order: q.sort_order,
    };

    if selected.len() == 1 {
        let srv = &selected[0];
        let conn = match state.storage.get_server_connection(srv.id).await {
            Ok(c) => c,
            Err(e) => return err_resp(e),
        };
        let adapter = state.adapter_for(srv.server_type);
        return match adapter.list_media_items(&conn, &query).await {
            Ok(mut page) => {
                if let Some(sb) = query.sort_by {
                    let order = query.sort_order.unwrap_or(SortOrder::Asc);
                    sort_media_items(&mut page.items, sb, order, query.folder_mode);
                }
                Json(page).into_response()
            }
            Err(e) => err_resp(e),
        };
    }

    // 多服务器视图并发拉取，并设置独立单源超时，避免单台慢服务器阻塞全局首页或媒体库
    let per_server_timeout = if query
        .search
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        MULTI_SERVER_SEARCH_TIMEOUT
    } else {
        MULTI_SERVER_MEDIA_TIMEOUT
    };
    let mut set = JoinSet::new();
    for srv in selected {
        let st = state.clone();
        let q_clone = query.clone();
        set.spawn(async move {
            let Ok(conn) = st.storage.get_server_connection(srv.id).await else {
                return (Vec::new(), 0u64);
            };
            let adapter = st.adapter_for(srv.server_type);
            match tokio::time::timeout(
                per_server_timeout,
                adapter.list_media_items(&conn, &q_clone),
            )
            .await
            {
                Ok(Ok(page)) => (page.items, page.total_count),
                Ok(Err(e)) => {
                    warn!(server_id = %srv.id, error = %e, "Failed querying items from server");
                    (Vec::new(), 0u64)
                }
                Err(_) => {
                    warn!(server_id = %srv.id, "Timed out querying items from server");
                    (Vec::new(), 0u64)
                }
            }
        });
    }

    let mut combined_items = Vec::new();
    let mut total_count = 0u64;
    while let Some(res) = set.join_next().await {
        if let Ok((mut items, count)) = res {
            total_count += count;
            combined_items.append(&mut items);
        }
    }

    if let Some(sb) = query.sort_by {
        let order = query.sort_order.unwrap_or(SortOrder::Asc);
        sort_media_items(&mut combined_items, sb, order, query.folder_mode);
    } else if query.latest_only {
        sort_media_items(
            &mut combined_items,
            MediaSortBy::DateAdded,
            SortOrder::Desc,
            false,
        );
    }

    Json(json!({ "items": combined_items, "total_count": total_count })).into_response()
}

async fn get_media_detail(
    State(state): State<AppState>,
    Path((server_id, external_id)): Path<(Uuid, String)>,
) -> Response {
    let conn = match state.storage.get_server_connection(server_id).await {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };
    match get_cached_media_item(&state, &conn, &external_id).await {
        Ok(item) => Json(item).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn update_media_detail(
    State(state): State<AppState>,
    Path((server_id, external_id)): Path<(Uuid, String)>,
    Json(payload): Json<UpdateMediaItemMetadata>,
) -> Response {
    let conn = match state.storage.get_server_connection(server_id).await {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };
    let adapter = state.adapter_for(conn.server.server_type);
    match adapter
        .update_media_item(&conn, &external_id, &payload)
        .await
    {
        Ok(item) => {
            {
                let mut guard = state.item_detail_cache.write().await;
                guard.remove(&(server_id, external_id.clone()));
                guard.insert(
                    (server_id, item.external_id.clone()),
                    (Instant::now(), item.clone()),
                );
            }
            info!(
                server_id = %server_id,
                server_type = conn.server.server_type.as_str(),
                item_id = %external_id,
                "Updated upstream media metadata"
            );
            Json(item).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn delete_media_item(
    State(state): State<AppState>,
    Path((server_id, external_id)): Path<(Uuid, String)>,
) -> Response {
    let conn = match state.storage.get_server_connection(server_id).await {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };
    let adapter = state.adapter_for(conn.server.server_type);
    match adapter.delete_media_item(&conn, &external_id).await {
        Ok(()) => {
            {
                let mut guard = state.item_detail_cache.write().await;
                guard.remove(&(server_id, external_id.clone()));
            }
            info!(
                server_id = %server_id,
                server_type = conn.server.server_type.as_str(),
                item_id = %external_id,
                "Deleted upstream media item"
            );
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize)]
struct RefreshLibraryPayload {
    server_id: Uuid,
    library_id: Option<String>,
}

async fn refresh_library(
    State(state): State<AppState>,
    Json(payload): Json<RefreshLibraryPayload>,
) -> Response {
    let conn = match state.storage.get_server_connection(payload.server_id).await {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };
    {
        let mut guard = state.item_detail_cache.write().await;
        guard.retain(|(sid, _), _| *sid != payload.server_id);
    }
    let adapter = state.adapter_for(conn.server.server_type);
    match adapter
        .refresh_library(&conn, payload.library_id.as_deref())
        .await
    {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn files_list_roots(State(state): State<AppState>) -> Response {
    Json(state.file_manager.list_roots()).into_response()
}

#[derive(Deserialize)]
struct FileListQuery {
    root_id: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    search: Option<String>,
    #[serde(default)]
    recursive: bool,
}

async fn files_list_dir(State(state): State<AppState>, Query(q): Query<FileListQuery>) -> Response {
    let result = if q.recursive {
        if let Some(kw) = q.search.as_deref().filter(|s| !s.trim().is_empty()) {
            state.file_manager.search_dir(&q.root_id, &q.path, kw).await
        } else {
            state.file_manager.list_dir(&q.root_id, &q.path).await
        }
    } else {
        state.file_manager.list_dir(&q.root_id, &q.path).await
    };
    match result {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn files_mkdir(State(state): State<AppState>, Json(req): Json<MkdirRequest>) -> Response {
    match state.file_manager.mkdir(&req).await {
        Ok(entry) => (StatusCode::CREATED, Json(entry)).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn files_rename(State(state): State<AppState>, Json(req): Json<RenameRequest>) -> Response {
    match state.file_manager.rename(&req).await {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn files_move(State(state): State<AppState>, Json(req): Json<MoveRequest>) -> Response {
    match state.file_manager.move_entry(&req).await {
        Ok(entry) => Json(entry).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn files_delete_entry(
    State(state): State<AppState>,
    Json(req): Json<DeleteEntryRequest>,
) -> Response {
    match state.file_manager.delete_entry(&req).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err_resp(e),
    }
}

async fn files_stream_entry(
    State(state): State<AppState>,
    Query(q): Query<FileListQuery>,
    req_headers: HeaderMap,
) -> Response {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let (abs_path, _) = match state.file_manager.resolve_existing(&q.root_id, &q.path) {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    if !abs_path.is_file() {
        return err_resp(AppError::BadRequest("requested path is not a file".into()));
    }
    let mut file = match tokio::fs::File::open(&abs_path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let total_size = match file.metadata().await {
        Ok(m) => m.len(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let ct = content_type_for_path(&abs_path);

    if let Some(range_hdr) = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some(spec) = range_hdr.strip_prefix("bytes=") {
            let first = spec.split(',').next().unwrap_or("");
            if let Some((start_s, end_s)) = first.split_once('-') {
                let start: u64 = start_s.parse().unwrap_or(0);
                let end: u64 = end_s
                    .parse::<u64>()
                    .unwrap_or_else(|_| total_size.saturating_sub(1))
                    .min(total_size.saturating_sub(1));
                if start <= end && start < total_size {
                    let len = end - start + 1;
                    if file.seek(std::io::SeekFrom::Start(start)).await.is_ok() {
                        let limited = file.take(len);
                        let stream = ReaderStream::new(limited);
                        return Response::builder()
                            .status(StatusCode::PARTIAL_CONTENT)
                            .header(header::CONTENT_TYPE, ct)
                            .header(header::ACCEPT_RANGES, "bytes")
                            .header(
                                header::CONTENT_RANGE,
                                format!("bytes {start}-{end}/{total_size}"),
                            )
                            .header(header::CONTENT_LENGTH, len.to_string())
                            .body(Body::from_stream(stream))
                            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                    }
                }
            }
        }
    }

    let stream = ReaderStream::new(file);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ct)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total_size.to_string())
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[derive(Deserialize)]
struct ImageQuery {
    kind: Option<ImageKind>,
}

async fn proxy_media_image(
    State(state): State<AppState>,
    Path((server_id, external_id)): Path<(Uuid, String)>,
    Query(q): Query<ImageQuery>,
) -> Response {
    let conn = match state.storage.get_server_connection(server_id).await {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };
    let adapter = state.adapter_for(conn.server.server_type);
    let resolved =
        match adapter.resolve_image_url(&conn, &external_id, q.kind.unwrap_or(ImageKind::Poster)) {
            Ok(r) => r,
            Err(e) => return err_resp(e),
        };

    let mut req = state.stream_http.get(&resolved.url);
    for (k, v) in resolved.headers {
        req = req.header(k, v);
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => return err_resp(AppError::Upstream(format!("image proxy failed: {e}"))),
    };

    if !resp.status().is_success() {
        return StatusCode::NOT_FOUND.into_response();
    }

    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();

    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ct)
        .header(header::CACHE_CONTROL, "public, max-age=86400")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[derive(Deserialize)]
struct StartPlaybackPayload {
    server_id: Uuid,
    external_item_id: String,
    media_source_id: Option<String>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    force_method: Option<PlaybackMethod>,
    max_height: Option<u32>,
    max_bitrate_kbps: Option<u32>,
    #[serde(default)]
    burn_in_subtitle: bool,
    #[serde(default)]
    start_position_secs: f64,
    #[serde(default)]
    capabilities: PlaybackCapabilities,
}

async fn create_playback_session(
    State(state): State<AppState>,
    Json(payload): Json<StartPlaybackPayload>,
) -> Response {
    let conn = match state.storage.get_server_connection(payload.server_id).await {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };

    let adapter = state.adapter_for(conn.server.server_type);
    let item = match get_cached_media_item(&state, &conn, &payload.external_item_id).await {
        Ok(i) => i,
        Err(e) => return err_resp(e),
    };

    let Some(source) = AppState::first_source(&item, payload.media_source_id.as_deref()) else {
        return err_resp(AppError::NotFound(
            "media item has no playable media sources".into(),
        ));
    };

    let settings = state.storage.get_settings().await.unwrap_or_default();
    let hw_report = get_cached_hardware_report(&state).await.ok();

    // Auto-select default text subtitle if none explicitly specified and default exists
    let decision_req = DecisionRequest {
        audio_stream_index: payload.audio_stream_index,
        subtitle_stream_index: payload.subtitle_stream_index,
        force_method: payload.force_method,
        max_height: payload.max_height,
        max_bitrate_kbps: payload.max_bitrate_kbps,
        burn_in_subtitle: payload.burn_in_subtitle,
    };

    let mut decision = decide_playback(
        &source,
        &payload.capabilities,
        hw_report.as_ref(),
        &settings,
        &decision_req,
    );

    let resolved_stream = match adapter.resolve_direct_stream(&conn, &item.external_id, &source) {
        Ok(r) => r,
        Err(e) => return err_resp(e),
    };

    let session_id = Uuid::new_v4();
    let bridge_token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let mut transcode_job_id = None;

    // 清理超时闲置会话（>4h）并限制最大会话数，防止浏览器异常关闭导致内存无限增长
    {
        let mut guard = state.sessions.write().await;
        let max_idle = Duration::from_secs(4 * 3600);
        guard.retain(|_, v| v.last_accessed.elapsed() < max_idle);
        if guard.len() >= 256 {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.last_accessed)
                .map(|(k, _)| *k)
            {
                guard.remove(&oldest_key);
            }
        }
    }

    let subtitles: Vec<SubtitleTrackInfo> = source
        .subtitle_streams
        .iter()
        .map(|s| SubtitleTrackInfo {
            stream_index: s.index,
            language: s.language.clone(),
            title: s.title.clone(),
            codec: s.codec.clone(),
            is_default: s.is_default,
            is_forced: s.is_forced,
            is_text_based: s.is_text_based,
            url: if s.is_text_based {
                Some(format!(
                    "/api/v1/playback/sessions/{session_id}/subtitles/{}",
                    s.index
                ))
            } else {
                None
            },
        })
        .collect();

    let (stream_type, playback_url) = match decision.method {
        PlaybackMethod::DirectPlay => (
            StreamDeliveryType::Native,
            format!("/api/v1/playback/sessions/{session_id}/stream"),
        ),
        PlaybackMethod::Remux | PlaybackMethod::Transcode => {
            let primary_video = source
                .video_streams
                .iter()
                .find(|v| v.is_default)
                .or_else(|| source.video_streams.first());
            let source_video_codec = primary_video.map(|v| v.codec.clone());
            let source_video_profile = primary_video.and_then(|v| v.profile.clone());
            let source_video_bit_depth = primary_video.and_then(|v| v.bit_depth);

            // 所有转码/封装任务（含 Emby/Jellyfin/Plex/WebDAV/Samba）统一经内部桥接端口读取，
            // 并使用单会话随机 X-Bridge-Token，确保上游媒体服务器凭据与 SMP_INTERNAL_TOKEN 绝不进入 FFmpeg argv。
            let provisional = PlaybackSession {
                session_id,
                server_id: conn.server.id,
                server_type: conn.server.server_type,
                external_item_id: item.external_id.clone(),
                media_source_id: source.external_id.clone(),
                decision: decision.clone(),
                stream_type: StreamDeliveryType::Hls,
                playback_url: format!("/api/v1/playback/sessions/{session_id}/hls/index.m3u8"),
                transcode_job_id: None,
                subtitles: subtitles.clone(),
                audio_tracks: source.audio_streams.clone(),
                duration_secs: source.duration_secs.or(item.runtime_secs),
                start_position_secs: payload.start_position_secs.max(0.0),
                created_at: Utc::now(),
            };
            {
                let mut guard = state.sessions.write().await;
                guard.insert(
                    session_id,
                    ActivePlaybackSession {
                        session: provisional,
                        item_title: item.title.clone(),
                        source: source.clone(),
                        upstream_stream_url: resolved_stream.url.clone(),
                        upstream_headers: resolved_stream.headers.clone(),
                        bridge_token: bridge_token.clone(),
                        last_accessed: Instant::now(),
                    },
                );
            }

            let transcode_source_url = format!(
                "{}/api/v1/internal/sessions/{session_id}/raw",
                state.internal_base_url.trim_end_matches('/')
            );
            let transcode_source_headers = vec![("X-Bridge-Token".into(), bridge_token.clone())];

            // 将上游全局流索引转换为媒体文件内的音频相对序号，
            // 防止 Jellyfin/Emby 外挂字幕占位（如 index=0 为外部 ASS）导致 FFmpeg 映射不到音轨。
            let audio_ordinal = decision.selected_audio_stream_index.and_then(|sel_idx| {
                source
                    .audio_streams
                    .iter()
                    .position(|a| a.index == sel_idx)
                    .map(|pos| pos as i32)
            });

            // 严格区分「内封图形字幕（PGS/VobSub -> overlay）」与「文本字幕（外挂/内封 SRT/ASS -> libass subtitles=）」：
            // 绝不再出现外挂字幕序号变 None 却仍返回 subtitle_mode=burn_in 的静默丢字幕缺陷。
            let mut embedded_subtitle_ordinal: Option<i32> = None;
            let mut burn_in_subtitle_file: Option<String> = None;
            if decision.subtitle_mode == SubtitleMode::BurnIn {
                let selected_sub = decision
                    .selected_subtitle_stream_index
                    .and_then(|idx| source.subtitle_streams.iter().find(|s| s.index == idx));
                match selected_sub {
                    Some(sub) if !sub.is_external && !sub.is_text_based => {
                        embedded_subtitle_ordinal = source
                            .subtitle_streams
                            .iter()
                            .filter(|s| !s.is_external)
                            .position(|s| s.index == sub.index)
                            .map(|pos| pos as i32);
                    }
                    Some(sub) if sub.is_text_based => {
                        // 提取文本字幕为 WebVTT 并写入共享 subtitles 缓存，交由 FFmpeg libass 烧录
                        match prepare_text_subtitle_for_burn_in(
                            &state,
                            &conn,
                            &item.external_id,
                            &source,
                            sub.index,
                            &transcode_source_url,
                            &transcode_source_headers,
                            session_id,
                        )
                        .await
                        {
                            Ok(fname) => {
                                burn_in_subtitle_file = Some(fname);
                            }
                            Err(e) => {
                                state.sessions.write().await.remove(&session_id);
                                return err_resp(AppError::Transcoder(format!(
                                    "failed preparing text subtitle for burn-in: {e}"
                                )));
                            }
                        }
                    }
                    _ => {
                        state.sessions.write().await.remove(&session_id);
                        return err_resp(AppError::BadRequest(
                            "requested burn-in subtitle stream is unavailable for server-side burn-in".into(),
                        ));
                    }
                }
            }

            let job_req = StartJobRequest {
                session_id,
                source_url: transcode_source_url,
                source_headers: transcode_source_headers,
                source_video_codec,
                source_video_profile,
                source_video_bit_depth,
                burn_in_subtitle_file,
                duration_secs: source.duration_secs.or(item.runtime_secs),
                target: TranscodeTargetConfig {
                    mode: decision.method,
                    video_codec: decision.target_video_codec.clone(),
                    audio_codec: decision.target_audio_codec.clone(),
                    max_height: decision.target_max_height,
                    video_bitrate_kbps: decision.target_video_bitrate_kbps,
                    audio_stream_index: audio_ordinal,
                    subtitle_stream_index: embedded_subtitle_ordinal,
                    burn_in_subtitle: decision.subtitle_mode == SubtitleMode::BurnIn,
                    start_time_secs: payload.start_position_secs.max(0.0),
                    preferred_acceleration: decision.acceleration,
                    allow_software_fallback: settings.allow_software_fallback,
                },
            };

            match state.transcoder.start_job(&job_req).await {
                Ok(job) => {
                    decision.acceleration = job.active_acceleration;
                    let _ = state.storage.upsert_transcode_job(&job).await;
                    transcode_job_id = Some(job.job_id);
                    (
                        StreamDeliveryType::Hls,
                        format!("/api/v1/playback/sessions/{session_id}/hls/index.m3u8"),
                    )
                }
                Err(e) => {
                    state.sessions.write().await.remove(&session_id);
                    let _ = tokio::fs::remove_file(
                        state
                            .transcode_dir
                            .join("subtitles")
                            .join(format!("burn-{session_id}.vtt")),
                    )
                    .await;
                    return err_resp(e);
                }
            }
        }
    };

    let session = PlaybackSession {
        session_id,
        server_id: conn.server.id,
        server_type: conn.server.server_type,
        external_item_id: item.external_id.clone(),
        media_source_id: source.external_id.clone(),
        decision: decision.clone(),
        stream_type,
        playback_url,
        transcode_job_id,
        subtitles,
        audio_tracks: source.audio_streams.clone(),
        duration_secs: source.duration_secs.or(item.runtime_secs),
        start_position_secs: payload.start_position_secs.max(0.0),
        created_at: Utc::now(),
    };

    info!(
        session_id = %session.session_id,
        server_type = session.server_type.as_str(),
        item_id = %session.external_item_id,
        method = ?session.decision.method,
        reason = ?session.decision.reason,
        accel = ?session.decision.acceleration,
        transcode_job_id = ?session.transcode_job_id,
        "Created playback session"
    );

    {
        let mut guard = state.sessions.write().await;
        guard.insert(
            session_id,
            ActivePlaybackSession {
                session: session.clone(),
                item_title: item.title.clone(),
                source: source.clone(),
                upstream_stream_url: resolved_stream.url,
                upstream_headers: resolved_stream.headers,
                bridge_token,
                last_accessed: Instant::now(),
            },
        );
    }

    // Record history and notify upstream server asynchronously
    let play_method_label = match decision.method {
        PlaybackMethod::DirectPlay => "DirectPlay",
        PlaybackMethod::Remux => "DirectStream",
        PlaybackMethod::Transcode => "Transcode",
    };

    let _ = state
        .storage
        .record_playback_history(&PlaybackHistoryEntry {
            session_id: session_id.to_string(),
            server_id: conn.server.id,
            external_item_id: item.external_id.clone(),
            title: item.title.clone(),
            method: format!("{:?}", decision.method),
            reason: format!("{:?}", decision.reason),
            position_secs: payload.start_position_secs.max(0.0),
            duration_secs: session.duration_secs,
            updated_at: Utc::now(),
        })
        .await;

    let report = PlaybackReport {
        session_id: session_id.to_string(),
        external_item_id: item.external_id,
        media_source_id: source.external_id,
        position_secs: payload.start_position_secs.max(0.0),
        duration_secs: session.duration_secs,
        is_paused: false,
        play_method: play_method_label.into(),
    };
    let _ = adapter.report_playback_started(&conn, &report).await;

    (StatusCode::CREATED, Json(session)).into_response()
}

async fn get_playback_session(
    State(state): State<AppState>,
    Path(session_id): Path<Uuid>,
) -> Response {
    let guard = state.sessions.read().await;
    match guard.get(&session_id) {
        Some(active) => {
            let mut session = active.session.clone();
            if let Some(job_id) = session.transcode_job_id {
                if let Ok(job) = state.transcoder.get_job(job_id).await {
                    session.decision.acceleration = job.active_acceleration;
                }
            }
            Json(session).into_response()
        }
        None => err_resp(AppError::NotFound(format!(
            "playback session {session_id} not found"
        ))),
    }
}

#[derive(Deserialize)]
struct ProgressPayload {
    position_secs: f64,
    #[serde(default)]
    is_paused: bool,
}

async fn report_playback_progress(
    State(state): State<AppState>,
    Path(session_id): Path<Uuid>,
    Json(payload): Json<ProgressPayload>,
) -> Response {
    let active = {
        let mut guard = state.sessions.write().await;
        if let Some(a) = guard.get_mut(&session_id) {
            a.last_accessed = Instant::now();
            Some(a.clone())
        } else {
            None
        }
    };
    let Some(active) = active else {
        return err_resp(AppError::NotFound(format!(
            "playback session {session_id} not found"
        )));
    };

    let _ = state
        .storage
        .record_playback_history(&PlaybackHistoryEntry {
            session_id: session_id.to_string(),
            server_id: active.session.server_id,
            external_item_id: active.session.external_item_id.clone(),
            title: active.item_title.clone(),
            method: format!("{:?}", active.session.decision.method),
            reason: format!("{:?}", active.session.decision.reason),
            position_secs: payload.position_secs.max(0.0),
            duration_secs: active.session.duration_secs,
            updated_at: Utc::now(),
        })
        .await;

    // 同步刷新关联转码任务的 last_accessed，避免长时间暂停时分片目录被 30 分钟定时器提前清理
    let job_alive = if let Some(job_id) = active.session.transcode_job_id {
        state.transcoder.get_job(job_id).await.is_ok()
    } else {
        true
    };

    if let Ok(conn) = state
        .storage
        .get_server_connection(active.session.server_id)
        .await
    {
        let adapter = state.adapter_for(conn.server.server_type);
        let play_method = match active.session.decision.method {
            PlaybackMethod::DirectPlay => "DirectPlay",
            PlaybackMethod::Remux => "DirectStream",
            PlaybackMethod::Transcode => "Transcode",
        };
        let report = PlaybackReport {
            session_id: session_id.to_string(),
            external_item_id: active.session.external_item_id,
            media_source_id: active.session.media_source_id,
            position_secs: payload.position_secs.max(0.0),
            duration_secs: active.session.duration_secs,
            is_paused: payload.is_paused,
            play_method: play_method.into(),
        };
        let _ = adapter.report_playback_progress(&conn, &report).await;
    }

    Json(json!({ "ok": true, "job_alive": job_alive })).into_response()
}

#[derive(Deserialize, Default)]
struct StopQuery {
    position_secs: Option<f64>,
}

async fn stop_playback_session(
    State(state): State<AppState>,
    Path(session_id): Path<Uuid>,
    Query(q): Query<StopQuery>,
) -> Response {
    let removed = {
        let mut guard = state.sessions.write().await;
        guard.remove(&session_id)
    };
    let Some(active) = removed else {
        return StatusCode::NO_CONTENT.into_response();
    };

    if let Some(job_id) = active.session.transcode_job_id {
        if let Ok(job) = state.transcoder.cancel_job(job_id, Some(session_id)).await {
            let _ = state.storage.upsert_transcode_job(&job).await;
        }
    }
    let _ = tokio::fs::remove_file(
        state
            .transcode_dir
            .join("subtitles")
            .join(format!("burn-{session_id}.vtt")),
    )
    .await;

    if let Ok(conn) = state
        .storage
        .get_server_connection(active.session.server_id)
        .await
    {
        let adapter = state.adapter_for(conn.server.server_type);
        let report = PlaybackReport {
            session_id: session_id.to_string(),
            external_item_id: active.session.external_item_id,
            media_source_id: active.session.media_source_id,
            position_secs: q
                .position_secs
                .unwrap_or(active.session.start_position_secs),
            duration_secs: active.session.duration_secs,
            is_paused: true,
            play_method: format!("{:?}", active.session.decision.method),
        };
        let _ = adapter.report_playback_stopped(&conn, &report).await;
    }

    info!(session_id = %session_id, "Stopped playback session");
    StatusCode::NO_CONTENT.into_response()
}

/// 将 `smbclient get ... -` 的标准输出、子进程与临时凭据守卫绑定到同一个 AsyncRead 中，
/// 确保 HTTP 响应流读取完成或断开时自动终止子进程并删除 0600 临时凭据文件。
struct SmbChildReader {
    stdout: tokio::process::ChildStdout,
    _child: tokio::process::Child,
    _auth_guard: Option<smp_samba::TempAuthFile>,
}

impl tokio::io::AsyncRead for SmbChildReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.stdout).poll_read(cx, buf)
    }
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.iter()
        .zip(bb.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

fn parse_byte_range(header_val: &str, total_size: u64) -> Option<(u64, u64)> {
    if total_size == 0 {
        return None;
    }
    let spec = header_val.strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    if start_s.is_empty() {
        // 后缀范围：bytes=-N
        let suffix: u64 = end_s.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_size.saturating_sub(suffix);
        return Some((start, total_size - 1));
    }
    let start: u64 = start_s.parse().ok()?;
    let end: u64 = if end_s.is_empty() {
        total_size - 1
    } else {
        end_s.parse::<u64>().ok()?.min(total_size - 1)
    };
    if start <= end && start < total_size {
        Some((start, end))
    } else {
        None
    }
}

/// 通过 `SambaAdapter::open_file_stream` 将 SMB 共享文件按 HTTP 200 / 206 流式转发给浏览器或内部转码器。
/// 当 `allow_range == false`（如内网转码桥接读取非 MP4/MOV 容器时），声明 `Accept-Ranges: none` 并直接顺序输出，
/// 避免 FFmpeg 探测 AVI 尾部 `idx1` 索引时触发 `smbclient` 整文件空读丢弃，将起播耗时从数十秒降至 1~2 秒。
async fn stream_smb_session(
    state: &AppState,
    active: &ActivePlaybackSession,
    req_headers: &HeaderMap,
    allow_range: bool,
) -> Response {
    use tokio::io::AsyncReadExt;

    let Some(rel_path) = active.upstream_stream_url.strip_prefix("smp-smb://") else {
        return err_resp(AppError::Internal(
            "invalid SMB session stream marker".into(),
        ));
    };
    let conn = match state
        .storage
        .get_server_connection(active.session.server_id)
        .await
    {
        Ok(c) => c,
        Err(e) => return err_resp(e),
    };

    let mut proc = match state.samba.open_file_stream(&conn, rel_path).await {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    let Some(mut stdout) = proc.child.stdout.take() else {
        return err_resp(AppError::Upstream(
            "smbclient stream missing stdout pipe".into(),
        ));
    };

    let ct = content_type_for_path(std::path::Path::new(rel_path));
    let total_size = active.source.size_bytes;

    if allow_range {
        if let (Some(total), Some(range_hdr)) = (
            total_size,
            req_headers.get(header::RANGE).and_then(|v| v.to_str().ok()),
        ) {
            if let Some((start, end)) = parse_byte_range(range_hdr, total) {
                if start > 0 {
                    let mut skip = (&mut stdout).take(start);
                    if tokio::io::copy(&mut skip, &mut tokio::io::sink())
                        .await
                        .is_err()
                    {
                        return err_resp(AppError::Upstream(
                            "failed seeking SMB stream to requested byte range".into(),
                        ));
                    }
                }
                let len = end - start + 1;
                let reader = SmbChildReader {
                    stdout,
                    _child: proc.child,
                    _auth_guard: proc._auth_guard,
                };
                let stream = ReaderStream::new(reader.take(len));
                return Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, ct)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {start}-{end}/{total}"),
                    )
                    .header(header::CONTENT_LENGTH, len.to_string())
                    .body(Body::from_stream(stream))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }

    let reader = SmbChildReader {
        stdout,
        _child: proc.child,
        _auth_guard: proc._auth_guard,
    };
    let stream = ReaderStream::new(reader);
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ct)
        .header(
            header::ACCEPT_RANGES,
            if allow_range { "bytes" } else { "none" },
        );
    if let Some(total) = total_size {
        builder = builder.header(header::CONTENT_LENGTH, total.to_string());
    }
    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// 仅限 Docker 内网转码服务调用的原始会话流桥接端点。
/// 支持两种鉴权方式（均使用常量时间比较）：
/// 1. 单会话随机 `X-Bridge-Token`（转码 FFmpeg 默认携带，杜绝上游服务器令牌与全局内部令牌出现在 `/proc/<pid>/cmdline`）
/// 2. 全局内部令牌 `X-Internal-Token`
async fn internal_raw_session_stream(
    State(state): State<AppState>,
    Path(session_id): Path<Uuid>,
    req_headers: HeaderMap,
) -> Response {
    let active = {
        let mut guard = state.sessions.write().await;
        if let Some(a) = guard.get_mut(&session_id) {
            a.last_accessed = Instant::now();
            Some(a.clone())
        } else {
            None
        }
    };

    let internal_tok = req_headers
        .get("x-internal-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let bridge_tok = req_headers
        .get("x-bridge-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let internal_ok =
        !state.internal_token.is_empty() && constant_time_eq(internal_tok, &state.internal_token);
    let bridge_ok = active.as_ref().is_some_and(|a| {
        !a.bridge_token.is_empty() && constant_time_eq(bridge_tok, &a.bridge_token)
    });

    if !internal_ok && !bridge_ok {
        return err_resp(AppError::Unauthorized(
            "missing or invalid internal bridge token".into(),
        ));
    }

    let Some(active) = active else {
        return err_resp(AppError::NotFound("playback session not found".into()));
    };

    if active.upstream_stream_url.starts_with("smp-smb://") {
        // 仅对可能将 moov 原子放在文件尾部的 MP4/MOV/M4V 保留字节范围跳转；
        // 对 AVI/MKV/FLV/RM/WMV 等顺序流式容器禁用 Range，避免 FFmpeg 探测尾部索引触发 SMB 整文件空读。
        let allow_range = matches!(
            active.source.container.to_ascii_lowercase().as_str(),
            "mp4" | "m4v" | "mov"
        );
        return stream_smb_session(&state, &active, &req_headers, allow_range).await;
    }

    proxy_http_upstream_stream(&state, &active, &req_headers).await
}

async fn proxy_http_upstream_stream(
    state: &AppState,
    active: &ActivePlaybackSession,
    req_headers: &HeaderMap,
) -> Response {
    let mut req = state.stream_http.get(&active.upstream_stream_url);
    for (k, v) in &active.upstream_headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(range) = req_headers.get(header::RANGE) {
        req = req.header(header::RANGE, range);
    }

    let upstream = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return err_resp(AppError::Upstream(format!(
                "direct stream proxy error: {e}"
            )))
        }
    };

    let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::OK);
    let mut builder = Response::builder().status(status);

    for hdr in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::ETAG,
    ] {
        if let Some(val) = upstream.headers().get(&hdr) {
            builder = builder.header(hdr, val);
        }
    }

    if upstream.headers().get(header::ACCEPT_RANGES).is_none() {
        builder = builder.header(header::ACCEPT_RANGES, "bytes");
    }

    let stream = upstream.bytes_stream();
    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Proxies byte-range HTTP/SMB streaming for Direct Play without exposing media server tokens to the browser.
async fn proxy_direct_stream(
    State(state): State<AppState>,
    Path(session_id): Path<Uuid>,
    req_headers: HeaderMap,
) -> Response {
    let active = {
        let guard = state.sessions.read().await;
        guard.get(&session_id).cloned()
    };
    let Some(active) = active else {
        return err_resp(AppError::NotFound("playback session not found".into()));
    };

    if active.upstream_stream_url.starts_with("smp-smb://") {
        return stream_smb_session(&state, &active, &req_headers, true).await;
    }

    proxy_http_upstream_stream(&state, &active, &req_headers).await
}

async fn proxy_hls_file(
    State(state): State<AppState>,
    Path((session_id, filename)): Path<(Uuid, String)>,
) -> Response {
    let job_id = {
        let guard = state.sessions.read().await;
        guard
            .get(&session_id)
            .and_then(|a| a.session.transcode_job_id)
    };
    let Some(job_id) = job_id else {
        return err_resp(AppError::NotFound(
            "no transcode job associated with session".into(),
        ));
    };

    match state.transcoder.fetch_job_file(job_id, &filename).await {
        Ok((ct, cc, bytes)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, ct)
            .header(header::CACHE_CONTROL, cc)
            .body(Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        Err(e) => err_resp(e),
    }
}

/// 轻量级 SRT → WebVTT 转换器，用于直接转换 WebDAV/Samba 的外挂 `.srt` 字幕。
fn srt_to_webvtt(raw: &str) -> String {
    let cleaned = raw.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if cleaned.trim_start().starts_with("WEBVTT") {
        return cleaned;
    }
    let mut out = String::with_capacity(cleaned.len() + 16);
    out.push_str("WEBVTT\n\n");
    for line in cleaned.lines() {
        if line.contains("-->") {
            out.push_str(&line.replace(',', "."));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// Serves normalized WebVTT subtitles for a session.
/// Tries upstream server VTT first; falls back to FFmpeg extraction/conversion in the transcoder.
async fn serve_session_subtitle(
    State(state): State<AppState>,
    Path((session_id, stream_index)): Path<(Uuid, i32)>,
) -> Response {
    let active = {
        let guard = state.sessions.read().await;
        guard.get(&session_id).cloned()
    };
    let Some(active) = active else {
        return err_resp(AppError::NotFound("playback session not found".into()));
    };

    // 1. Try upstream server subtitle endpoint first (fast path for Emby/Jellyfin VTT, Plex/WebDAV/Samba external subs)
    if let Ok(conn) = state
        .storage
        .get_server_connection(active.session.server_id)
        .await
    {
        let adapter = state.adapter_for(conn.server.server_type);
        if let Ok(Some(sub_res)) = adapter.resolve_subtitle_stream(
            &conn,
            &active.session.external_item_id,
            &active.source,
            stream_index,
        ) {
            if let Some(smb_rel) = sub_res.url.strip_prefix("smp-smb://") {
                if let Ok(bytes) = state.samba.read_small_file(&conn, smb_rel).await {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    let vtt = srt_to_webvtt(&text);
                    return (
                        StatusCode::OK,
                        [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
                        vtt,
                    )
                        .into_response();
                }
            } else {
                let mut req = state.stream_http.get(&sub_res.url);
                for (k, v) in &sub_res.headers {
                    req = req.header(k.as_str(), v.as_str());
                }
                if let Ok(resp) = req.send().await {
                    if resp.status().is_success() {
                        if let Ok(text) = resp.text().await {
                            // 剔除 UTF-8 BOM（\u{feff}）：Jellyfin/Emby 输出的 Stream.vtt 开头常带 BOM，
                            // Rust 的 trim_start() 不会去除 \u{feff}，必须显式 strip。
                            let stripped = text.trim_start_matches('\u{feff}');
                            if stripped.trim_start().starts_with("WEBVTT") {
                                return (
                                    StatusCode::OK,
                                    [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
                                    stripped.to_string(),
                                )
                                    .into_response();
                            }
                            // If upstream returned SRT/ASS (e.g., Plex/WebDAV external SRT), convert via transcoder or local SRT converter
                            if let Ok(vtt) = state
                                .transcoder
                                .extract_subtitle_vtt(&ExtractSubtitleRequest {
                                    source_url: sub_res.url.clone(),
                                    source_headers: sub_res.headers.clone(),
                                    stream_index: None,
                                })
                                .await
                            {
                                if vtt.contains("-->") {
                                    return (
                                        StatusCode::OK,
                                        [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
                                        vtt,
                                    )
                                        .into_response();
                                }
                            }
                            if stripped.contains("-->") {
                                return (
                                    StatusCode::OK,
                                    [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
                                    srt_to_webvtt(stripped),
                                )
                                    .into_response();
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Fallback: extract embedded subtitle stream via internal bridge (keeps upstream tokens out of FFmpeg argv)
    let extract_url = format!(
        "{}/api/v1/internal/sessions/{session_id}/raw",
        state.internal_base_url.trim_end_matches('/')
    );
    let extract_headers = vec![("X-Bridge-Token".into(), active.bridge_token.clone())];

    let embedded_sub_ordinal = active
        .source
        .subtitle_streams
        .iter()
        .filter(|s| !s.is_external)
        .position(|s| s.index == stream_index)
        .map(|pos| pos as i32);

    match state
        .transcoder
        .extract_subtitle_vtt(&ExtractSubtitleRequest {
            source_url: extract_url,
            source_headers: extract_headers,
            stream_index: embedded_sub_ordinal,
        })
        .await
    {
        Ok(vtt) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
            vtt,
        )
            .into_response(),
        Err(e) => err_resp(e),
    }
}

#[derive(Serialize)]
struct HistoryItemDto {
    session_id: String,
    server_id: Uuid,
    external_item_id: String,
    title: String,
    method: String,
    reason: String,
    position_secs: f64,
    duration_secs: Option<f64>,
    updated_at: chrono::DateTime<Utc>,
}

async fn list_playback_history(State(state): State<AppState>) -> Response {
    match state.storage.list_recent_history(20).await {
        Ok(list) => {
            let mapped: Vec<HistoryItemDto> = list
                .into_iter()
                .map(|h| HistoryItemDto {
                    session_id: h.session_id,
                    server_id: h.server_id,
                    external_item_id: h.external_item_id,
                    title: h.title,
                    method: h.method,
                    reason: h.reason,
                    position_secs: h.position_secs,
                    duration_secs: h.duration_secs,
                    updated_at: h.updated_at,
                })
                .collect();
            Json(mapped).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn list_transcodes(State(state): State<AppState>) -> Response {
    match state.transcoder.list_jobs().await {
        Ok(jobs) => Json(jobs).into_response(),
        Err(e) => err_resp(e),
    }
}

/// 提取文本字幕（外挂或内封 SRT/ASS/VTT）并写入共享 `cache/transcode/subtitles/burn-<session_id>.vtt`，
/// 供转码器 FFmpeg 通过 libass `subtitles=` 滤镜执行真实硬烧录。
#[allow(clippy::too_many_arguments)]
async fn prepare_text_subtitle_for_burn_in(
    state: &AppState,
    conn: &ServerConnection,
    external_item_id: &str,
    source: &smp_core::MediaSource,
    stream_index: i32,
    bridge_url: &str,
    bridge_headers: &[(String, String)],
    session_id: Uuid,
) -> Result<String, AppError> {
    let adapter = state.adapter_for(conn.server.server_type);
    let mut vtt_content: Option<String> = None;

    if let Ok(Some(sub_res)) =
        adapter.resolve_subtitle_stream(conn, external_item_id, source, stream_index)
    {
        if let Some(smb_rel) = sub_res.url.strip_prefix("smp-smb://") {
            if let Ok(bytes) = state.samba.read_small_file(conn, smb_rel).await {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let vtt = srt_to_webvtt(&text);
                if vtt.contains("-->") {
                    vtt_content = Some(vtt);
                }
            }
        } else {
            let mut req = state.stream_http.get(&sub_res.url);
            for (k, v) in &sub_res.headers {
                req = req.header(k.as_str(), v.as_str());
            }
            if let Ok(resp) = req.send().await {
                if resp.status().is_success() {
                    if let Ok(text) = resp.text().await {
                        let stripped = text.trim_start_matches('\u{feff}');
                        if stripped.trim_start().starts_with("WEBVTT") {
                            vtt_content = Some(stripped.to_string());
                        } else if stripped.contains("-->") {
                            vtt_content = Some(srt_to_webvtt(stripped));
                        }
                    }
                }
            }
        }
    }

    if vtt_content.is_none() {
        let embedded_sub_ordinal = source
            .subtitle_streams
            .iter()
            .filter(|s| !s.is_external)
            .position(|s| s.index == stream_index)
            .map(|pos| pos as i32);
        if embedded_sub_ordinal.is_some() {
            let extracted = state
                .transcoder
                .extract_subtitle_vtt(&ExtractSubtitleRequest {
                    source_url: bridge_url.to_string(),
                    source_headers: bridge_headers.to_vec(),
                    stream_index: embedded_sub_ordinal,
                })
                .await?;
            if extracted.contains("-->") {
                vtt_content = Some(extracted);
            }
        }
    }

    let Some(vtt) = vtt_content else {
        return Err(AppError::NotFound(
            "could not obtain text subtitle cues for burn-in".into(),
        ));
    };

    let sub_dir = state.transcode_dir.join("subtitles");
    tokio::fs::create_dir_all(&sub_dir)
        .await
        .map_err(|e| AppError::Transcoder(format!("failed creating subtitle dir: {e}")))?;
    let fname = format!("burn-{session_id}.vtt");
    tokio::fs::write(sub_dir.join(&fname), vtt.as_bytes())
        .await
        .map_err(|e| AppError::Transcoder(format!("failed writing burn-in subtitle: {e}")))?;
    Ok(fname)
}

#[derive(Deserialize)]
struct CancelTranscodeQuery {
    session_id: Option<Uuid>,
}

async fn cancel_transcode(
    State(state): State<AppState>,
    Path(job_id): Path<Uuid>,
    Query(q): Query<CancelTranscodeQuery>,
) -> Response {
    // 强制校验归属 session_id，防止任意请求凭 job_id 取消他人正在进行的转码任务（AGENTS.md §11）
    let Some(sid) = q.session_id else {
        return err_resp(AppError::BadRequest(
            "session_id query parameter is required to verify transcode job ownership".into(),
        ));
    };
    match state.transcoder.cancel_job(job_id, Some(sid)).await {
        Ok(job) => {
            let _ = state.storage.upsert_transcode_job(&job).await;
            Json(job).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn get_hardware(State(state): State<AppState>) -> Response {
    match get_cached_hardware_report(&state).await {
        Ok(report) => Json(report).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn refresh_hardware(State(state): State<AppState>) -> Response {
    match state.transcoder.refresh_hardware().await {
        Ok(report) => {
            let mut guard = state.hardware_cache.write().await;
            *guard = Some((Instant::now(), report.clone()));
            Json(report).into_response()
        }
        Err(e) => err_resp(e),
    }
}

async fn get_settings(State(state): State<AppState>) -> Response {
    match state.storage.get_settings().await {
        Ok(s) => Json(s).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn update_settings(
    State(state): State<AppState>,
    Json(settings): Json<AppSettings>,
) -> Response {
    match state.storage.save_settings(&settings).await {
        Ok(saved) => Json(saved).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn fframes_status(State(state): State<AppState>) -> Response {
    Json(state.fframes.status().await).into_response()
}

async fn fframes_render(
    State(state): State<AppState>,
    Json(req): Json<FframesRenderRequest>,
) -> Response {
    match state.fframes.render_clip(req).await {
        Ok(clip) => (StatusCode::CREATED, Json(clip)).into_response(),
        Err(e) => err_resp(e),
    }
}

async fn fframes_delete_clip(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Response {
    match state.fframes.delete_clip(&filename).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => err_resp(e),
    }
}

const MAX_STUDIO_UPLOAD_BYTES: u64 = 200 * 1024 * 1024;

/// 接收浏览器上传的本地短视频（multipart/form-data，上限 200MB），
/// 落盘至隔离临时目录后交由内部转码容器渲染为快启 MP4 与封面图，返回可直接播放与下载的成片信息。
async fn fframes_render_upload(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Response {
    use tokio::io::AsyncWriteExt;

    let uploads_dir = state.fframes.clips_dir().join("_uploads");
    if let Err(e) = tokio::fs::create_dir_all(&uploads_dir).await {
        return err_resp(AppError::Internal(format!(
            "failed preparing studio upload dir: {e}"
        )));
    }

    let upload_id = Uuid::new_v4();
    let mut uploaded_rel: Option<String> = None;
    let mut uploaded_abs: Option<PathBuf> = None;
    let mut orig_filename: Option<String> = None;
    let mut title = String::new();
    let mut subtitle = String::new();
    let mut max_height: u32 = 1080;
    let mut prepend_intro = false;
    let mut start_secs: Option<f64> = None;
    let mut duration_secs: Option<f64> = None;

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let field_name = field.name().unwrap_or("").to_string();
        match field_name.as_str() {
            "file" => {
                let fname = field.file_name().unwrap_or("video.mp4").to_string();
                let ext = std::path::Path::new(&fname)
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("mp4")
                    .to_ascii_lowercase();
                if !matches!(
                    ext.as_str(),
                    "mp4" | "mov" | "mkv" | "webm" | "m4v" | "flv" | "ts" | "avi"
                ) {
                    if let Some(p) = uploaded_abs.take() {
                        let _ = tokio::fs::remove_file(p).await;
                    }
                    return err_resp(AppError::BadRequest(format!(
                        "unsupported video extension '.{ext}'; allowed: mp4, mov, mkv, webm, m4v, flv, ts, avi"
                    )));
                }
                orig_filename = Some(fname);
                let tmp_name = format!("src-{upload_id}.{ext}");
                let tmp_abs = uploads_dir.join(&tmp_name);
                let mut file = match tokio::fs::File::create(&tmp_abs).await {
                    Ok(f) => f,
                    Err(e) => {
                        return err_resp(AppError::Internal(format!(
                            "failed creating temp upload file: {e}"
                        )));
                    }
                };
                let mut written: u64 = 0;
                loop {
                    match field.chunk().await {
                        Ok(Some(chunk)) => {
                            written += chunk.len() as u64;
                            if written > MAX_STUDIO_UPLOAD_BYTES {
                                drop(file);
                                let _ = tokio::fs::remove_file(&tmp_abs).await;
                                return err_resp(AppError::BadRequest(
                                    "uploaded video exceeds 200 MB limit".into(),
                                ));
                            }
                            if let Err(e) = file.write_all(&chunk).await {
                                drop(file);
                                let _ = tokio::fs::remove_file(&tmp_abs).await;
                                return err_resp(AppError::Internal(format!(
                                    "failed saving uploaded video: {e}"
                                )));
                            }
                        }
                        Ok(None) => break,
                        Err(e) => {
                            drop(file);
                            let _ = tokio::fs::remove_file(&tmp_abs).await;
                            return err_resp(AppError::BadRequest(format!(
                                "failed reading uploaded file stream: {e}"
                            )));
                        }
                    }
                }
                let _ = file.flush().await;
                if written == 0 {
                    let _ = tokio::fs::remove_file(&tmp_abs).await;
                    return err_resp(AppError::BadRequest("uploaded file is empty".into()));
                }
                uploaded_rel = Some(format!("_uploads/{tmp_name}"));
                uploaded_abs = Some(tmp_abs);
            }
            "title" => {
                if let Ok(v) = field.text().await {
                    title = v.trim().chars().take(60).collect();
                }
            }
            "subtitle" => {
                if let Ok(v) = field.text().await {
                    subtitle = v.trim().chars().take(80).collect();
                }
            }
            "max_height" => {
                if let Ok(v) = field.text().await {
                    if let Ok(h) = v.trim().parse::<u32>() {
                        max_height = match h {
                            0..=540 => 480,
                            541..=800 => 720,
                            _ => 1080,
                        };
                    }
                }
            }
            "prepend_intro" => {
                if let Ok(v) = field.text().await {
                    prepend_intro = matches!(v.trim(), "true" | "1" | "on" | "yes");
                }
            }
            "start_secs" => {
                if let Ok(v) = field.text().await {
                    start_secs = v
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite() && *n > 0.0);
                }
            }
            "duration_secs" => {
                if let Ok(v) = field.text().await {
                    duration_secs = v
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|n| n.is_finite() && *n >= 1.0);
                }
            }
            _ => {}
        }
    }

    let Some(input_rel_path) = uploaded_rel else {
        return err_resp(AppError::BadRequest(
            "missing 'file' field in multipart upload".into(),
        ));
    };

    if title.is_empty() {
        title = orig_filename
            .as_deref()
            .and_then(|n| std::path::Path::new(n).file_stem().and_then(|s| s.to_str()))
            .unwrap_or("自定义短视频")
            .chars()
            .take(60)
            .collect();
    }

    // 若用户勾选了前置影院片头，先使用 fframes 生成临时 6 秒片头
    let mut intro_rel_path: Option<String> = None;
    let mut intro_abs: Option<PathBuf> = None;
    if prepend_intro && state.fframes.is_available() {
        let intro_name = format!("intro-{upload_id}.mp4");
        let intro_path = uploads_dir.join(&intro_name);
        let intro_sub = if subtitle.is_empty() {
            format!("{max_height}p  ·  H.264 / AAC  ·  SmartMediaPlayer")
        } else {
            subtitle.clone()
        };
        if let Err(e) = state
            .fframes
            .render_temp_intro(&intro_path, &title, &intro_sub)
            .await
        {
            if let Some(p) = uploaded_abs {
                let _ = tokio::fs::remove_file(p).await;
            }
            return err_resp(e);
        }
        intro_rel_path = Some(format!("_uploads/{intro_name}"));
        intro_abs = Some(intro_path);
    }

    let ts = Utc::now().timestamp();
    let short_id = &upload_id.simple().to_string()[..6];
    let stem = format!("upload-{ts}-{short_id}");
    let output_filename = format!("{stem}.mp4");
    let poster_filename = format!("{stem}.png");

    let render_res = state
        .transcoder
        .render_studio_clip(&RenderStudioClipRequest {
            input_rel_path,
            intro_rel_path,
            output_filename,
            poster_filename,
            max_height,
            start_secs,
            duration_secs,
        })
        .await;

    // 无论渲染成功或失败，立刻清理上传与临时片头源文件
    if let Some(p) = uploaded_abs {
        let _ = tokio::fs::remove_file(p).await;
    }
    if let Some(p) = intro_abs {
        let _ = tokio::fs::remove_file(p).await;
    }

    match render_res {
        Ok(res) => {
            let accel_label = format!("{:?}", res.acceleration).to_uppercase();
            let final_subtitle = if subtitle.is_empty() {
                if prepend_intro && state.fframes.is_available() {
                    format!("{max_height}p · 含影院片头 · {accel_label}")
                } else {
                    format!("{max_height}p · H.264 / AAC · {accel_label}")
                }
            } else {
                subtitle
            };
            let clip = state
                .fframes
                .register_uploaded_clip(
                    &stem,
                    title,
                    final_subtitle,
                    res.duration_secs,
                    res.size_bytes,
                    res.poster_generated,
                )
                .await;
            (StatusCode::CREATED, Json(clip)).into_response()
        }
        Err(e) => err_resp(e),
    }
}

#[derive(Deserialize, Default)]
struct ClipServeQuery {
    #[serde(default)]
    download: Option<String>,
}

impl ClipServeQuery {
    fn is_download(&self) -> bool {
        matches!(
            self.download.as_deref().map(str::trim),
            Some("1") | Some("true") | Some("TRUE") | Some("yes")
        )
    }
}

async fn fframes_serve_clip(
    State(state): State<AppState>,
    Path(filename): Path<String>,
    Query(q): Query<ClipServeQuery>,
    req_headers: HeaderMap,
) -> Response {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};

    let is_download = q.is_download();
    let path = match state.fframes.resolve_clip(&filename) {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    let mut file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let total_size = match file.metadata().await {
        Ok(m) => m.len(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    if !is_download {
        if let Some(range_hdr) = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
            if let Some(spec) = range_hdr.strip_prefix("bytes=") {
                let first = spec.split(',').next().unwrap_or("");
                if let Some((start_s, end_s)) = first.split_once('-') {
                    let start: u64 = start_s.parse().unwrap_or(0);
                    let end: u64 = end_s
                        .parse::<u64>()
                        .unwrap_or_else(|_| total_size.saturating_sub(1))
                        .min(total_size.saturating_sub(1));
                    if start <= end && start < total_size {
                        let len = end - start + 1;
                        if file.seek(std::io::SeekFrom::Start(start)).await.is_ok() {
                            let limited = file.take(len);
                            let stream = ReaderStream::new(limited);
                            return Response::builder()
                                .status(StatusCode::PARTIAL_CONTENT)
                                .header(header::CONTENT_TYPE, "video/mp4")
                                .header(header::ACCEPT_RANGES, "bytes")
                                .header(
                                    header::CONTENT_RANGE,
                                    format!("bytes {start}-{end}/{total_size}"),
                                )
                                .header(header::CONTENT_LENGTH, len.to_string())
                                .body(Body::from_stream(stream))
                                .unwrap_or_else(|_| {
                                    StatusCode::INTERNAL_SERVER_ERROR.into_response()
                                });
                        }
                    }
                }
            }
        }
    }

    let stream = ReaderStream::new(file);
    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total_size.to_string());
    if is_download {
        builder = builder.header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        );
    }
    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn fframes_serve_asset(
    State(state): State<AppState>,
    Path(filename): Path<String>,
) -> Response {
    let path = match state.fframes.resolve_asset(&filename) {
        Ok(p) => p,
        Err(e) => return err_resp(e),
    };
    let bytes = match tokio::fs::read(&path).await {
        Ok(b) => b,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let ct = if filename.ends_with(".vtt") {
        "text/vtt; charset=utf-8"
    } else if filename.ends_with(".png") {
        "image/png"
    } else {
        "image/jpeg"
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, ct)
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fframes_ext::FframesExtension;
    use crate::transcoder_client::TranscoderClient;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use smp_core::SecretVault;
    use smp_storage::Storage;
    use tower::ServiceExt;

    #[tokio::test]
    async fn api_health_settings_and_servers_flow() {
        let vault = SecretVault::from_raw_key(b"server-test-key");
        let storage = Storage::connect_in_memory(vault).await.unwrap();
        let transcoder =
            TranscoderClient::new("http://127.0.0.1:1".into(), "test-token".into()).unwrap();
        let fframes = FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
        let state = AppState::new(storage, transcoder, fframes).unwrap();
        let app = build_app_router(state, None);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = resp.into_body().collect().await.unwrap().to_bytes();
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["database"], true);

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/settings")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        // File manager HTTP route flow using an isolated temp media root
        let tmp_media = std::env::temp_dir().join(format!("smp-api-fm-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_media).unwrap();
        let fm = crate::file_manager::FileManager::from_paths(vec![tmp_media.clone()]);
        let vault2 = SecretVault::from_raw_key(b"server-test-key-2");
        let storage2 = Storage::connect_in_memory(vault2).await.unwrap();
        let transcoder2 =
            TranscoderClient::new("http://127.0.0.1:1".into(), "test-token".into()).unwrap();
        let fframes2 =
            FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
        let state2 = AppState::with_file_manager(storage2, transcoder2, fframes2, fm).unwrap();
        let fm_app = build_app_router(state2, None);

        let roots_resp = fm_app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/files/roots")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(roots_resp.status(), StatusCode::OK);
        let roots_bytes = roots_resp.into_body().collect().await.unwrap().to_bytes();
        let roots_json: serde_json::Value = serde_json::from_slice(&roots_bytes).unwrap();
        let root_id = roots_json[0]["id"].as_str().unwrap().to_string();

        let mkdir_resp = fm_app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/files/mkdir")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "root_id": root_id, "parent_path": "", "name": "Anime" })
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(mkdir_resp.status(), StatusCode::CREATED);

        let del_resp = fm_app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/v1/files/entry")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "root_id": root_id, "path": "Anime", "confirm": true }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_resp.status(), StatusCode::NO_CONTENT);
        let _ = std::fs::remove_dir_all(&tmp_media);
    }

    #[test]
    fn byte_range_and_srt_helpers_work() {
        assert_eq!(parse_byte_range("bytes=0-99", 500), Some((0, 99)));
        assert_eq!(parse_byte_range("bytes=100-", 500), Some((100, 499)));
        assert_eq!(parse_byte_range("bytes=-50", 500), Some((450, 499)));
        assert_eq!(parse_byte_range("bytes=600-700", 500), None);

        let srt = "\u{feff}1\r\n00:00:01,250 --> 00:00:04,500\r\n你好世界\r\n";
        let vtt = srt_to_webvtt(srt);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:01.250 --> 00:00:04.500"));
        assert!(vtt.contains("你好世界"));

        let bom_vtt = "\u{feff}WEBVTT\r\n\r\n00:00:01.000 --> 00:00:03.000\r\n弹幕测试\r\n";
        assert!(bom_vtt
            .trim_start_matches('\u{feff}')
            .trim_start()
            .starts_with("WEBVTT"));

        assert!(constant_time_eq("secret-token", "secret-token"));
        assert!(!constant_time_eq("secret-token", "secret-tokeN"));
        assert!(!constant_time_eq("short", "longer"));
    }

    #[tokio::test]
    async fn internal_raw_stream_requires_valid_token() {
        let vault = SecretVault::from_raw_key(b"server-test-key-3");
        let storage = Storage::connect_in_memory(vault).await.unwrap();
        let transcoder =
            TranscoderClient::new("http://127.0.0.1:1".into(), "test-token".into()).unwrap();
        let fframes = FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
        let state = AppState::new(storage, transcoder, fframes).unwrap();
        let app = build_app_router(state, None);

        let unauth = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/v1/internal/sessions/{}/raw", Uuid::new_v4()))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn cors_blocks_evil_origin_cancel_requires_session_and_optional_admin_auth_works() {
        let vault = SecretVault::from_raw_key(b"server-test-key-4");
        let storage = Storage::connect_in_memory(vault).await.unwrap();
        let transcoder =
            TranscoderClient::new("http://127.0.0.1:1".into(), "test-token".into()).unwrap();
        let fframes = FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
        let mut state = AppState::new(storage, transcoder, fframes).unwrap();
        state.admin_token = Some("super-admin-pass".into());
        let app = build_app_router(state, None);

        // 1. 恶意跨源预检不得返回 Access-Control-Allow-Origin: *
        let preflight = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri("/api/v1/files/entry")
                    .header("Origin", "https://evil.example.com")
                    .header("Access-Control-Request-Method", "DELETE")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(preflight
            .headers()
            .get("access-control-allow-origin")
            .is_none());

        // 2. 开启 SMP_ADMIN_TOKEN 时未携带令牌访问写/管理接口必须返回 401
        let unauth_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/servers/{}", Uuid::new_v4()))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_del.status(), StatusCode::UNAUTHORIZED);

        // 3. 携带正确令牌但取消转码未携带 session_id 时必须返回 400（阻断越权盲删他人转码任务）
        let missing_sid = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/transcodes/{}/cancel", Uuid::new_v4()))
                    .header("X-Admin-Token", "super-admin-pass")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_sid.status(), StatusCode::BAD_REQUEST);
    }
}
