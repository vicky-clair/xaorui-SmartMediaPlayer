//! 主服务调用内部转码子系统（smart-media-transcoder）的 HTTP 客户端封装。
//! 仅通过 Docker 内部网络通信，并自动附加 X-Internal-Token 共享密钥鉴权。

use bytes::Bytes;
use smp_core::{
    AppError, AppResult, ExtractSubtitleRequest, HardwareReport, RenderStudioClipRequest,
    RenderStudioClipResponse, StartJobRequest, TranscodeJob,
};
use std::time::Duration;
use uuid::Uuid;

/// 将内部转码服务返回的 HTTP 错误状态精确映射为可透传的 `AppError`（GFR-006 / ADR-0007 §3）：
/// 忠实保留 `400`/`403`/`404`/`409`，仅将传输故障或 `5xx` 映射为 `AppError::Transcoder` (`502`)。
fn map_transcoder_http_error(context: &str, status: reqwest::StatusCode, body: &str) -> AppError {
    let parsed_msg = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("message")
                .and_then(|m| m.as_str())
                .map(str::to_string)
        })
        .filter(|m| !m.trim().is_empty())
        .or_else(|| {
            let trimmed = body.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        })
        .unwrap_or_else(|| format!("{context} returned HTTP {status}"));

    match status.as_u16() {
        400 => AppError::BadRequest(parsed_msg),
        403 => AppError::Forbidden(parsed_msg),
        404 => AppError::NotFound(parsed_msg),
        409 => AppError::Conflict(parsed_msg),
        _ => AppError::Transcoder(format!("{context} (HTTP {status}): {parsed_msg}")),
    }
}

#[derive(Clone)]
pub struct TranscoderClient {
    base_url: String,
    internal_token: String,
    http: reqwest::Client,
}

impl TranscoderClient {
    pub fn new(base_url: String, internal_token: String) -> AppResult<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .connect_timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()
            .map_err(|e| {
                AppError::Internal(format!("failed creating transcoder http client: {e}"))
            })?;

        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            internal_token,
            http,
        })
    }

    pub async fn health_check(&self) -> bool {
        let url = format!("{}/internal/health", self.base_url);
        matches!(self.http.get(&url).send().await, Ok(r) if r.status().is_success())
    }

    pub async fn hardware_report(&self) -> AppResult<HardwareReport> {
        let url = format!("{}/internal/hardware", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Internal-Token", &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("transcoder unreachable: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Transcoder(format!(
                "transcoder hardware endpoint returned HTTP {}",
                resp.status()
            )));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid hardware report: {e}")))
    }

    pub async fn refresh_hardware(&self) -> AppResult<HardwareReport> {
        let url = format!("{}/internal/hardware/refresh", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("X-Internal-Token", &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("transcoder unreachable: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::Transcoder(format!(
                "transcoder hardware refresh returned HTTP {}",
                resp.status()
            )));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid hardware report: {e}")))
    }

    pub async fn start_job(&self, req: &StartJobRequest) -> AppResult<TranscodeJob> {
        let url = format!("{}/internal/jobs", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("X-Internal-Token", &self.internal_token)
            .json(req)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed starting transcode job: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(map_transcoder_http_error(
                "transcoder job start failed",
                status,
                &text,
            ));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid transcode job json: {e}")))
    }

    pub async fn list_jobs(&self) -> AppResult<Vec<TranscodeJob>> {
        let url = format!("{}/internal/jobs", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Internal-Token", &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed listing transcode jobs: {e}")))?;

        if !resp.status().is_success() {
            return Err(AppError::Transcoder(format!(
                "transcoder list jobs returned HTTP {}",
                resp.status()
            )));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid transcode jobs json: {e}")))
    }

    pub async fn get_job(&self, job_id: Uuid) -> AppResult<TranscodeJob> {
        let url = format!("{}/internal/jobs/{job_id}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Internal-Token", &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed fetching job: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(map_transcoder_http_error(
                "transcoder get job failed",
                status,
                &text,
            ));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid job json: {e}")))
    }

    pub async fn cancel_job(
        &self,
        job_id: Uuid,
        session_id: Option<Uuid>,
    ) -> AppResult<TranscodeJob> {
        let mut url = format!("{}/internal/jobs/{job_id}/cancel", self.base_url);
        if let Some(sid) = session_id {
            url.push_str(&format!("?session_id={sid}"));
        }
        let resp = self
            .http
            .post(&url)
            .header("X-Internal-Token", &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed cancelling job: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(map_transcoder_http_error(
                "transcoder cancel failed",
                status,
                &text,
            ));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid cancel job json: {e}")))
    }

    pub async fn fetch_job_file(
        &self,
        job_id: Uuid,
        filename: &str,
    ) -> AppResult<(String, String, Bytes)> {
        if !smp_core::is_safe_single_filename(filename) {
            return Err(AppError::BadRequest("invalid HLS segment filename".into()));
        }
        let url = format!("{}/internal/jobs/{job_id}/files/{filename}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .header("X-Internal-Token", &self.internal_token)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed fetching HLS file: {e}")))?;
        if resp.status().as_u16() == 404 {
            return Err(AppError::NotFound(format!(
                "segment '{filename}' not ready"
            )));
        }
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(map_transcoder_http_error(
                "transcoder segment fetch failed",
                status,
                &text,
            ));
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();
        let cache_control = resp
            .headers()
            .get(reqwest::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("no-cache")
            .to_string();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed reading segment bytes: {e}")))?;
        Ok((content_type, cache_control, bytes))
    }

    pub async fn extract_subtitle_vtt(&self, req: &ExtractSubtitleRequest) -> AppResult<String> {
        let url = format!("{}/internal/subtitles/extract", self.base_url);
        let resp = self
            .http
            .post(&url)
            .header("X-Internal-Token", &self.internal_token)
            .json(req)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed extracting subtitle: {e}")))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(map_transcoder_http_error(
                "subtitle extraction failed",
                status,
                &text,
            ));
        }
        resp.text()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed reading extracted VTT: {e}")))
    }

    /// 调用转码服务渲染工坊上传的短视频（最长 5 分钟超时）。
    pub async fn render_studio_clip(
        &self,
        req: &RenderStudioClipRequest,
    ) -> AppResult<RenderStudioClipResponse> {
        let url = format!("{}/internal/studio/render-clip", self.base_url);
        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(315))
            .header("X-Internal-Token", &self.internal_token)
            .json(req)
            .send()
            .await
            .map_err(|e| AppError::Transcoder(format!("failed invoking studio render: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(map_transcoder_http_error(
                "studio render failed",
                status,
                &text,
            ));
        }
        resp.json()
            .await
            .map_err(|e| AppError::Transcoder(format!("invalid studio render response: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_actionable_transcoder_statuses_faithfully() {
        let json_body =
            r#"{"code":"CONFLICT","message":"maximum concurrent transcode jobs (2) reached"}"#;
        let err_409 = map_transcoder_http_error("start", reqwest::StatusCode::CONFLICT, json_body);
        assert_eq!(err_409.status_code(), 409);
        assert!(err_409.to_string().contains("maximum concurrent"));

        let err_403 = map_transcoder_http_error(
            "cancel",
            reqwest::StatusCode::FORBIDDEN,
            r#"{"code":"FORBIDDEN","message":"session mismatch"}"#,
        );
        assert_eq!(err_403.status_code(), 403);

        let err_400 = map_transcoder_http_error("start", reqwest::StatusCode::BAD_REQUEST, "bad");
        assert_eq!(err_400.status_code(), 400);

        let err_404 = map_transcoder_http_error("get", reqwest::StatusCode::NOT_FOUND, "missing");
        assert_eq!(err_404.status_code(), 404);

        let err_500 =
            map_transcoder_http_error("start", reqwest::StatusCode::INTERNAL_SERVER_ERROR, "boom");
        assert_eq!(err_500.status_code(), 502);
    }
}
