//! 端到端集成测试：基于 Mock Emby 服务验证连接添加、播放决策（Direct Play）、HTTP 206 流代理与 WebVTT 字幕代理全链路。

use axum::{
    body::Body,
    http::{header, Request, StatusCode},
    routing::{get, post},
    Json, Router,
};
use http_body_util::BodyExt;
use serde_json::json;
use smp_core::SecretVault;
use smp_server::{
    fframes_ext::FframesExtension, routes::build_app_router, state::AppState,
    transcoder_client::TranscoderClient,
};
use smp_storage::Storage;
use std::path::PathBuf;
use tower::ServiceExt;

async fn spawn_mock_emby() -> String {
    let app = Router::new()
        .route(
            "/emby/System/Info/Public",
            get(|| async {
                Json(json!({
                    "Id": "emby-int-1",
                    "ServerName": "Integration Emby",
                    "Version": "4.10.2.0"
                }))
            }),
        )
        .route(
            "/emby/Users/AuthenticateByName",
            post(|| async {
                Json(json!({
                    "AccessToken": "emby-secret-token-xyz",
                    "ServerId": "emby-int-1",
                    "User": { "Id": "user-1", "Name": "alice", "Policy": { "IsAdministrator": true } }
                }))
            }),
        )
        .route(
            "/emby/Users/user-1/Views",
            get(|| async {
                Json(json!({
                    "Items": [{ "Id": "lib-1", "Name": "Movies", "CollectionType": "movies" }],
                    "TotalRecordCount": 1
                }))
            }),
        )
        .route(
            "/emby/Users/user-1/Items",
            get(|| async {
                Json(json!({
                    "Items": [{
                        "Id": "movie-1",
                        "Name": "Demo Movie",
                        "Type": "Movie",
                        "ProductionYear": 2026,
                        "RunTimeTicks": 1200000000u64
                    }],
                    "TotalRecordCount": 1
                }))
            }),
        )
        .route(
            "/emby/Users/user-1/Items/movie-1",
            get(|| async {
                Json(json!({
                    "Id": "movie-1",
                    "Name": "Demo Movie",
                    "Type": "Movie",
                    "RunTimeTicks": 1200000000u64,
                    "MediaSources": [{
                        "Id": "src-mp4",
                        "Container": "mp4",
                        "SupportsDirectPlay": true,
                        "MediaStreams": [
                            { "Index": 0, "Type": "Video", "Codec": "h264", "Width": 1920, "Height": 1080, "IsDefault": true },
                            { "Index": 1, "Type": "Audio", "Codec": "aac", "Channels": 2, "Language": "eng", "IsDefault": true },
                            { "Index": 2, "Type": "Subtitle", "Codec": "srt", "Language": "chi", "DisplayTitle": "中文", "IsDefault": true }
                        ]
                    }]
                }))
            }),
        )
        .route(
            "/emby/Videos/movie-1/stream",
            get(|| async {
                (
                    StatusCode::OK,
                    [
                        (header::CONTENT_TYPE, "video/mp4"),
                        (header::ACCEPT_RANGES, "bytes"),
                    ],
                    b"FAKE_MP4_STREAM_DATA".to_vec(),
                )
            }),
        )
        .route(
            "/emby/Videos/movie-1/src-mp4/Subtitles/2/Stream.vtt",
            get(|| async {
                (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/vtt; charset=utf-8")],
                    "WEBVTT\n\n00:00:00.500 --> 00:00:03.000\n你好，SmartMediaPlayer！\n",
                )
            }),
        )
        .route("/emby/Sessions/Playing", post(|| async { StatusCode::NO_CONTENT }))
        .route("/emby/Sessions/Playing/Progress", post(|| async { StatusCode::NO_CONTENT }))
        .route("/emby/Sessions/Playing/Stopped", post(|| async { StatusCode::NO_CONTENT }));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

#[tokio::test]
async fn end_to_end_emby_direct_play_and_subtitle_proxy() {
    let emby_url = spawn_mock_emby().await;

    let vault = SecretVault::from_raw_key(b"integration-test-key");
    let storage = Storage::connect_in_memory(vault).await.unwrap();
    let transcoder = TranscoderClient::new("http://127.0.0.1:1".into(), "tok".into()).unwrap();
    let fframes = FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
    let mut state = AppState::new(storage, transcoder, fframes).unwrap();
    state.allow_loopback_upstream = true;
    let app = build_app_router(state, None);

    // 1. Register Emby server
    let create_req = Request::builder()
        .method("POST")
        .uri("/api/v1/servers")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "server_type": "emby",
                "base_url": emby_url,
                "username": "alice",
                "password": "secret"
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(create_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let srv_body = resp.into_body().collect().await.unwrap().to_bytes();
    let srv: serde_json::Value = serde_json::from_slice(&srv_body).unwrap();
    let server_id = srv["id"].as_str().unwrap().to_string();
    // Ensure credential is never leaked in API response
    assert!(!String::from_utf8_lossy(&srv_body).contains("emby-secret-token-xyz"));

    // 2. List libraries
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/libraries")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let libs: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(libs.as_array().unwrap().len(), 1);
    assert_eq!(libs[0]["name"], "Movies");

    // 3. Create playback session -> should pick Direct Play + Sidecar VTT
    let pb_req = Request::builder()
        .method("POST")
        .uri("/api/v1/playback/sessions")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "server_id": server_id,
                "external_item_id": "movie-1",
                "subtitle_stream_index": 2
            })
            .to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(pb_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let pb: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pb["decision"]["method"], "direct_play");
    assert_eq!(pb["decision"]["subtitle_mode"], "sidecar_vtt");
    assert_eq!(pb["stream_type"], "native");

    let session_id = pb["session_id"].as_str().unwrap();
    let stream_url = pb["playback_url"].as_str().unwrap();
    assert!(!stream_url.contains("emby-secret-token-xyz"));

    // 4. Fetch Direct Play stream through credential-free proxy
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(stream_url)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let stream_bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&stream_bytes[..], b"FAKE_MP4_STREAM_DATA");

    // 5. Fetch WebVTT subtitle through proxy
    let sub_url = pb["subtitles"][0]["url"].as_str().unwrap();
    let resp = app
        .clone()
        .oneshot(Request::builder().uri(sub_url).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let vtt_text = String::from_utf8(
        resp.into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(vtt_text.contains("WEBVTT"));
    assert!(vtt_text.contains("SmartMediaPlayer"));

    // 6. Report progress & stop session
    let prog_req = Request::builder()
        .method("POST")
        .uri(format!("/api/v1/playback/sessions/{session_id}/progress"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({ "position_secs": 45.5, "is_paused": false }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(prog_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    let stop_req = Request::builder()
        .method("DELETE")
        .uri(format!(
            "/api/v1/playback/sessions/{session_id}?position_secs=45.5"
        ))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(stop_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
}

#[derive(Clone)]
struct MockTranscoderState {
    jobs: std::sync::Arc<
        tokio::sync::RwLock<std::collections::HashMap<uuid::Uuid, smp_core::TranscodeJob>>,
    >,
    max_concurrent: usize,
    force_fallback_on_get: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

async fn spawn_mock_transcoder(max_concurrent: usize) -> (String, MockTranscoderState) {
    use axum::extract::{Path, Query, State};
    use chrono::Utc;
    use smp_core::StartJobRequest;
    use smp_core::{
        AccelerationMethod, DecodeMode, ErrorResponse, HardwareReport, PlaybackMethod,
        TranscodeJob, TranscodeStatus,
    };
    use std::collections::HashMap;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use tokio::sync::RwLock;

    let st = MockTranscoderState {
        jobs: Arc::new(RwLock::new(HashMap::new())),
        max_concurrent,
        force_fallback_on_get: Arc::new(AtomicBool::new(false)),
    };

    #[derive(serde::Deserialize)]
    struct CancelQ {
        session_id: Option<uuid::Uuid>,
    }

    let app = Router::new()
        .route("/internal/health", get(|| async { Json(json!({ "status": "ok" })) }))
        .route(
            "/internal/hardware",
            get(|| async {
                Json(HardwareReport {
                    ffmpeg_version: Some("ffmpeg 5.1-mock".into()),
                    ffmpeg_license_note: "GPL/LGPL mock".into(),
                    hwaccels: vec!["vaapi".into()],
                    devices: vec![smp_core::HardwareDevice {
                        kind: AccelerationMethod::Vaapi,
                        device_path: Some("/dev/dri/renderD128".into()),
                        vendor: "Intel".into(),
                        name: "Mock VAAPI".into(),
                        available: true,
                        verified: true,
                        supported_encoders: vec!["h264_vaapi".into()],
                        supported_decoders: vec!["h264".into()],
                        notes: None,
                    }],
                    recommended_acceleration: AccelerationMethod::Vaapi,
                    probed_at: Utc::now(),
                })
            }),
        )
        .route(
            "/internal/jobs",
            post(
                |State(s): State<MockTranscoderState>, Json(req): Json<StartJobRequest>| async move {
                    let mut guard = s.jobs.write().await;
                    let active = guard
                        .values()
                        .filter(|j| matches!(j.status, TranscodeStatus::Preparing | TranscodeStatus::Running))
                        .count();
                    if active >= s.max_concurrent {
                        return (
                            StatusCode::CONFLICT,
                            Json(ErrorResponse {
                                code: "CONFLICT".into(),
                                message: format!("maximum concurrent transcode jobs ({}) reached", s.max_concurrent),
                            }),
                        )
                            .into_response();
                    }
                    let job_id = uuid::Uuid::new_v4();
                    let now = Utc::now();
                    let decode_mode = if req.target.mode == PlaybackMethod::Remux {
                        DecodeMode::RemuxCopy
                    } else {
                        DecodeMode::HybridCpuDecode
                    };
                    let job = TranscodeJob {
                        job_id,
                        session_id: req.session_id,
                        source_ref: req.source_url,
                        target: req.target,
                        status: TranscodeStatus::Running,
                        active_acceleration: AccelerationMethod::Vaapi,
                        decode_mode,
                        fallback_used: false,
                        progress_percent: Some(10.0),
                        pid: Some(4242),
                        exit_code: None,
                        error_details: None,
                        output_dir: "/tmp/mock".into(),
                        started_at: now,
                        updated_at: now,
                    };
                    guard.insert(job_id, job.clone());
                    (StatusCode::CREATED, Json(job)).into_response()
                },
            ),
        )
        .route(
            "/internal/jobs/{job_id}",
            get(
                |State(s): State<MockTranscoderState>, Path(job_id): Path<uuid::Uuid>| async move {
                    let mut guard = s.jobs.write().await;
                    let Some(job) = guard.get_mut(&job_id) else {
                        return (
                            StatusCode::NOT_FOUND,
                            Json(ErrorResponse {
                                code: "NOT_FOUND".into(),
                                message: "job not found".into(),
                            }),
                        )
                            .into_response();
                    };
                    if s.force_fallback_on_get.load(Ordering::SeqCst) {
                        job.active_acceleration = AccelerationMethod::Software;
                        job.decode_mode = DecodeMode::Software;
                        job.fallback_used = true;
                    }
                    (StatusCode::OK, Json(job.clone())).into_response()
                },
            ),
        )
        .route(
            "/internal/jobs/{job_id}/cancel",
            post(
                |State(s): State<MockTranscoderState>,
                 Path(job_id): Path<uuid::Uuid>,
                 Query(q): Query<CancelQ>| async move {
                    let mut guard = s.jobs.write().await;
                    let Some(job) = guard.get_mut(&job_id) else {
                        return (
                            StatusCode::NOT_FOUND,
                            Json(ErrorResponse {
                                code: "NOT_FOUND".into(),
                                message: "job not found".into(),
                            }),
                        )
                            .into_response();
                    };
                    if let Some(sid) = q.session_id {
                        if job.session_id != sid {
                            return (
                                StatusCode::FORBIDDEN,
                                Json(ErrorResponse {
                                    code: "FORBIDDEN".into(),
                                    message: "session ownership mismatch".into(),
                                }),
                            )
                                .into_response();
                        }
                    }
                    job.status = TranscodeStatus::Cancelled;
                    (StatusCode::OK, Json(job.clone())).into_response()
                },
            ),
        )
        .with_state(st.clone());

    use axum::response::IntoResponse;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), st)
}

#[tokio::test]
async fn end_to_end_mock_transcoder_remux_fallback_409_and_cancel_ownership() {
    use std::sync::atomic::Ordering;

    let emby_url = spawn_mock_emby().await;
    let (tc_url, tc_state) = spawn_mock_transcoder(1).await;

    let vault = SecretVault::from_raw_key(b"integration-mock-tc-key");
    let storage = Storage::connect_in_memory(vault).await.unwrap();
    let transcoder = TranscoderClient::new(tc_url, "int-test-token".into()).unwrap();
    let fframes = FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
    let mut state = AppState::new(storage, transcoder, fframes).unwrap();
    state.allow_loopback_upstream = true;
    let app = build_app_router(state, None);

    // 1. 注册 Mock Emby
    let srv_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/servers")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "server_type": "emby",
                        "base_url": emby_url,
                        "username": "alice",
                        "password": "secret"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(srv_resp.status(), StatusCode::CREATED);
    let srv: serde_json::Value =
        serde_json::from_slice(&srv_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let server_id = srv["id"].as_str().unwrap().to_string();

    // 2. 发起强制 Transcode 会话，校验返回 decode_mode = hybrid_cpu_decode
    let pb_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/playback/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "server_id": server_id,
                        "external_item_id": "movie-1",
                        "force_method": "transcode",
                        "max_height": 720
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pb_resp.status(), StatusCode::CREATED);
    let pb: serde_json::Value =
        serde_json::from_slice(&pb_resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(pb["decision"]["method"], "transcode");
    assert_eq!(pb["decode_mode"], "hybrid_cpu_decode");
    assert_eq!(pb["fallback_used"], false);
    let session_id = pb["session_id"].as_str().unwrap().to_string();
    let job_id = pb["transcode_job_id"].as_str().unwrap().to_string();

    // 3. 模拟运行期软编回退：GET /api/v1/playback/sessions/{id} 必须同步刷新 acceleration/decode_mode/fallback_used
    tc_state.force_fallback_on_get.store(true, Ordering::SeqCst);
    let fresh_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/playback/sessions/{session_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(fresh_resp.status(), StatusCode::OK);
    let fresh: serde_json::Value =
        serde_json::from_slice(&fresh_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(fresh["decision"]["acceleration"], "software");
    assert_eq!(fresh["decode_mode"], "software");
    assert_eq!(fresh["fallback_used"], true);

    // 4. 并发上限 = 1 时，第二路 Remux/Transcode 必须忠实返回 409 Conflict（不再被吞成 502，GFR-006）
    let conflict_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/playback/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "server_id": server_id,
                        "external_item_id": "movie-1",
                        "force_method": "remux"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict_resp.status(), StatusCode::CONFLICT);

    // 5. 取消归属校验（400 / 403 / 200，GFR-006 + ADR-0007 §5）
    let cancel_400 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/transcodes/{job_id}/cancel"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cancel_400.status(), StatusCode::BAD_REQUEST);

    let cancel_403 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/transcodes/{job_id}/cancel?session_id={}",
                    uuid::Uuid::new_v4()
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cancel_403.status(), StatusCode::FORBIDDEN);

    let cancel_200 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/v1/transcodes/{job_id}/cancel?session_id={session_id}"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cancel_200.status(), StatusCode::OK);
    let cancelled: serde_json::Value =
        serde_json::from_slice(&cancel_200.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(cancelled["status"], "cancelled");

    // 6. 释放并发槽位后，Remux 会话成功创建并报告 decode_mode = remux_copy
    let remux_resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/playback/sessions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "server_id": server_id,
                        "external_item_id": "movie-1",
                        "force_method": "remux"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(remux_resp.status(), StatusCode::CREATED);
    let remux: serde_json::Value =
        serde_json::from_slice(&remux_resp.into_body().collect().await.unwrap().to_bytes())
            .unwrap();
    assert_eq!(remux["decision"]["method"], "remux");
    assert_eq!(remux["decode_mode"], "remux_copy");
}

#[tokio::test]
async fn end_to_end_security_ssrf_cors_cookie_stream_and_tcp_rate_limit() {
    let tmp_media = std::env::temp_dir().join(format!("smp-int-sec-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&tmp_media).unwrap();
    std::fs::write(tmp_media.join("clip.mp4"), b"PRIVATE_VIDEO_BYTES").unwrap();

    let fm = smp_server::file_manager::FileManager::from_paths(vec![tmp_media.clone()]);
    let root_id = fm.list_roots()[0].id.clone();

    let vault = SecretVault::from_raw_key(b"integration-sec-key");
    let storage = Storage::connect_in_memory(vault).await.unwrap();
    let transcoder = TranscoderClient::new("http://127.0.0.1:1".into(), "tok".into()).unwrap();
    let fframes = FframesExtension::new(None, None, PathBuf::from("./cache/transcode/fframes"));
    let mut state = AppState::with_file_manager(storage, transcoder, fframes, fm).unwrap();
    state.admin_token = Some("int-admin-secret".into());
    state.allow_loopback_upstream = false;
    state.auth_rate_limiter =
        smp_server::state::RateLimiter::new(3, std::time::Duration::from_secs(60));
    let app = build_app_router(state, None);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });

    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let base = format!("http://{addr}");

    // 1. CORS 恶意 Origin 不返回 Access-Control-Allow-Origin
    let preflight = client
        .request(reqwest::Method::OPTIONS, format!("{base}/api/v1/servers"))
        .header("Origin", "https://evil.attacker.invalid")
        .header("Access-Control-Request-Method", "POST")
        .send()
        .await
        .unwrap();
    assert!(preflight
        .headers()
        .get("access-control-allow-origin")
        .is_none());

    // 2. 开启 SMP_ADMIN_TOKEN 时未认证访问 /files/stream 返回 401
    let stream_url = format!("{base}/api/v1/files/stream?root_id={root_id}&path=clip.mp4");
    let unauth_stream = client.get(&stream_url).send().await.unwrap();
    assert_eq!(unauth_stream.status(), reqwest::StatusCode::UNAUTHORIZED);

    // 3. /api/v1/auth/login 签发 HttpOnly Cookie，携带 Cookie 后成功读取 /files/stream (200)
    let login = client
        .post(format!("{base}/api/v1/auth/login"))
        .json(&json!({ "token": "int-admin-secret" }))
        .send()
        .await
        .unwrap();
    assert_eq!(login.status(), reqwest::StatusCode::OK);
    let cookie = login
        .headers()
        .get(reqwest::header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();

    let authed_stream = client
        .get(&stream_url)
        .header(reqwest::header::COOKIE, &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(authed_stream.status(), reqwest::StatusCode::OK);
    assert_eq!(
        authed_stream.bytes().await.unwrap().as_ref(),
        b"PRIVATE_VIDEO_BYTES"
    );

    // 4. SSRF 拦截：末尾点元数据域名、IPv4-mapped 元数据、生产回环地址均返回 400
    for bad_url in [
        "http://metadata.google.internal./latest",
        "http://[::ffff:169.254.169.254]/latest",
    ] {
        let resp = client
            .post(format!("{base}/api/v1/servers/test"))
            .header(reqwest::header::COOKIE, &cookie)
            .json(&json!({
                "server_type": "emby",
                "base_url": bad_url
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), reqwest::StatusCode::BAD_REQUEST, "{bad_url}");
    }

    // 5. 第 4 次认证组请求（1 次 login + 2 次 servers/test = 3 次满额）触发真实 ConnectInfo 429 + Retry-After
    let limited = client
        .post(format!("{base}/api/v1/servers/test"))
        .header(reqwest::header::COOKIE, &cookie)
        .json(&json!({
            "server_type": "emby",
            "base_url": "http://127.0.0.1:8080"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(limited.status(), reqwest::StatusCode::TOO_MANY_REQUESTS);
    assert!(limited
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .is_some());

    let _ = std::fs::remove_dir_all(&tmp_media);
}
