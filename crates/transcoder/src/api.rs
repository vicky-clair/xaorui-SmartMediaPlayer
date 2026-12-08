//! 内部转码服务 HTTP 控制接口（默认仅监听私有网络 8081，不对外暴露）。
//! 所有受控端点均受 X-Internal-Token 鉴权中间件保护。

use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use smp_core::{AppError, ErrorResponse};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::manager::{
    ExtractSubtitleRequest, RenderStudioClipRequest, StartJobRequest, TranscodeManager,
};

#[derive(Clone)]
pub struct TranscoderApiState {
    pub manager: TranscodeManager,
    pub internal_token: String,
}

pub fn build_router(state: TranscoderApiState) -> Router {
    let protected = Router::new()
        .route("/internal/hardware", get(get_hardware))
        .route("/internal/hardware/refresh", post(refresh_hardware))
        .route("/internal/jobs", get(list_jobs).post(start_job))
        .route("/internal/jobs/{job_id}", get(get_job))
        .route("/internal/jobs/{job_id}/cancel", post(cancel_job))
        .route(
            "/internal/jobs/{job_id}/files/{filename}",
            get(serve_job_file),
        )
        .route("/internal/subtitles/extract", post(extract_subtitle))
        .route("/internal/studio/render-clip", post(render_studio_clip))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            require_internal_token,
        ));

    Router::new()
        .route("/internal/health", get(health))
        .merge(protected)
        .with_state(state)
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

async fn require_internal_token(
    State(state): State<TranscoderApiState>,
    req: Request,
    next: Next,
) -> Response {
    let provided = req
        .headers()
        .get("X-Internal-Token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if state.internal_token.is_empty() || !constant_time_eq(provided, &state.internal_token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ErrorResponse {
                code: "UNAUTHORIZED".into(),
                message: "invalid internal transcoder token".into(),
            }),
        )
            .into_response();
    }
    next.run(req).await
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok", "service": "smart-media-transcoder" }))
}

async fn get_hardware(State(state): State<TranscoderApiState>) -> impl IntoResponse {
    Json(state.manager.hardware_report().await)
}

async fn refresh_hardware(State(state): State<TranscoderApiState>) -> impl IntoResponse {
    Json(state.manager.refresh_hardware().await)
}

async fn list_jobs(State(state): State<TranscoderApiState>) -> impl IntoResponse {
    Json(state.manager.list_jobs().await)
}

async fn start_job(
    State(state): State<TranscoderApiState>,
    Json(req): Json<StartJobRequest>,
) -> Response {
    match state.manager.start_job(req).await {
        Ok(job) => (StatusCode::CREATED, Json(job)).into_response(),
        Err(e) => error_response(e),
    }
}

async fn get_job(State(state): State<TranscoderApiState>, Path(job_id): Path<Uuid>) -> Response {
    match state.manager.get_job(job_id).await {
        Some(job) => Json(job).into_response(),
        None => error_response(AppError::NotFound(format!("job {job_id} not found"))),
    }
}

#[derive(Deserialize)]
struct CancelQuery {
    session_id: Option<Uuid>,
}

async fn cancel_job(
    State(state): State<TranscoderApiState>,
    Path(job_id): Path<Uuid>,
    Query(q): Query<CancelQuery>,
) -> Response {
    match state.manager.cancel_job(job_id, q.session_id).await {
        Ok(job) => Json(job).into_response(),
        Err(e) => error_response(e),
    }
}

async fn serve_job_file(
    State(state): State<TranscoderApiState>,
    Path((job_id, filename)): Path<(Uuid, String)>,
) -> Response {
    let path = match state.manager.resolve_job_file(job_id, &filename).await {
        Ok(p) => p,
        Err(e) => return error_response(e),
    };

    let content_type = if filename.ends_with(".m3u8") {
        "application/vnd.apple.mpegurl"
    } else if filename.ends_with(".ts") {
        "video/mp2t"
    } else if filename.ends_with(".m4s") || filename.ends_with(".mp4") {
        "video/mp4"
    } else {
        "application/octet-stream"
    };

    let file = match tokio::fs::File::open(&path).await {
        Ok(f) => f,
        Err(e) => return error_response(AppError::NotFound(format!("cannot open segment: {e}"))),
    };

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    let cache_control = if filename.ends_with(".m3u8") {
        "no-cache, no-store, must-revalidate"
    } else {
        "public, max-age=3600"
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, cache_control)
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn extract_subtitle(
    State(state): State<TranscoderApiState>,
    Json(req): Json<ExtractSubtitleRequest>,
) -> Response {
    match state.manager.extract_subtitle_vtt(req).await {
        Ok(vtt) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
            vtt,
        )
            .into_response(),
        Err(e) => error_response(e),
    }
}

async fn render_studio_clip(
    State(state): State<TranscoderApiState>,
    Json(req): Json<RenderStudioClipRequest>,
) -> Response {
    match state.manager.render_studio_clip(req).await {
        Ok(res) => Json(res).into_response(),
        Err(e) => error_response(e),
    }
}

fn error_response(err: AppError) -> Response {
    let status =
        StatusCode::from_u16(err.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, Json(ErrorResponse::from(&err))).into_response()
}
