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
    let state = AppState::new(storage, transcoder, fframes).unwrap();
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
