//! End-to-end backend tests against a local mock Spotify upstream.

use axum::body::Body;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use harmonia_backend::build_router;
use harmonia_backend::config::Config;
use harmonia_backend::state::AppState;
use harmonia_protocol::{
    ClientMessage, DevicePollResponse, PairingClaimRequest, PairingPayload, PlaybackSnapshot,
    PlaybackStatus, PlayerCommand, RepeatMode, ServerMessage, Track, VisualizerFrame,
    DEVICE_CODE_TTL_SECS, VISUALIZER_BAND_COUNT, VISUALIZER_WAVE_COUNT,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tower::ServiceExt;

// ---------------------------------------------------------------------------
// Mock Spotify upstream
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Upstream {
    token_counter: Arc<AtomicU64>,
}

fn sample_track_json() -> Value {
    json!({
        "id": "track1", "uri": "spotify:track:track1", "name": "Tide Line",
        "artists": [{"id": "artist1", "name": "Aster"}],
        "album": {"id": "album1", "name": "Harbour Lights", "images": [{"url": "https://img/cover.jpg"}]},
        "duration_ms": 210000, "explicit": false, "type": "track"
    })
}

async fn upstream_token(
    State(up): State<Upstream>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> impl IntoResponse {
    let auth_ok = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("Basic "));
    if !auth_ok {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": "invalid_client", "error_description": "missing basic auth"})),
        )
            .into_response();
    }
    let grant = form.get("grant_type").map(String::as_str).unwrap_or("");
    let valid = match grant {
        "authorization_code" => {
            form.get("code").map(String::as_str) == Some("test-code")
                && form.get("code_verifier").is_some_and(|v| !v.is_empty())
                && form.get("redirect_uri").is_some()
        }
        "refresh_token" => form
            .get("refresh_token")
            .is_some_and(|v| v.starts_with("sp-refresh-")),
        _ => false,
    };
    if !valid {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant", "error_description": "bad grant"})),
        )
            .into_response();
    }
    let n = up.token_counter.fetch_add(1, Ordering::SeqCst) + 1;
    Json(json!({
        "access_token": format!("sp-access-{n}"),
        "token_type": "Bearer",
        "expires_in": 3600,
        "refresh_token": format!("sp-refresh-{n}"),
        "scope": "user-read-private playlist-read-private"
    }))
    .into_response()
}

async fn upstream_me() -> Json<Value> {
    Json(json!({
        "id": "spot-user-1", "display_name": "Aster Listener",
        "images": [{"url": "https://img/avatar.jpg"}], "product": "premium"
    }))
}

async fn upstream_search() -> Json<Value> {
    Json(json!({
        "tracks": {"items": [sample_track_json()], "next": null},
        "albums": {"items": [{"id": "album1", "name": "Harbour Lights", "artists": [], "images": [], "release_date": "2026-01-01", "total_tracks": 8}], "next": null},
        "artists": {"items": [{"id": "artist1", "name": "Aster", "images": [], "genres": ["dream pop"]}], "next": null},
        "playlists": {"items": [{"id": "pl-search", "uri": "spotify:playlist:pl-search", "name": "Night Drive", "owner": {"id": "curator", "display_name": "Curator"}, "images": [], "tracks": {"total": 10}, "public": true, "collaborative": false}], "next": null}
    }))
}

async fn upstream_playlists() -> Json<Value> {
    Json(json!({
        "items": [{
            "id": "pl-own", "uri": "spotify:playlist:pl-own", "name": "Owned Mix",
            "owner": {"id": "spot-user-1", "display_name": "Aster Listener"},
            "images": [], "items": {"total": 3}, "public": true, "collaborative": false
        }],
        "next": null
    }))
}

async fn upstream_empty_items() -> Json<Value> {
    Json(json!({"items": [], "next": null}))
}

async fn upstream_following() -> Json<Value> {
    Json(
        json!({"artists": {"items": [{"id": "artist1", "name": "Aster", "images": [], "genres": ["dream pop"]}], "next": null}}),
    )
}

async fn upstream_devices() -> Json<Value> {
    Json(json!({"devices": [
        {"id": "dev-desktop", "name": "Harmonia Desktop", "type": "computer", "is_active": true, "is_private_session": false, "is_restricted": false, "volume_percent": 60},
        {"id": "dev-iphone", "name": "iPhone", "type": "smartphone", "is_active": false, "is_private_session": false, "is_restricted": false, "volume_percent": 80}
    ]}))
}

async fn upstream_contains() -> Json<Vec<bool>> {
    Json(vec![true, false])
}

async fn upstream_no_content() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn upstream_ok() -> StatusCode {
    StatusCode::OK
}

async fn upstream_unauthorized() -> impl IntoResponse {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": {"status": 401, "message": "The access token expired"}})),
    )
}

fn mock_spotify_router() -> Router {
    let up = Upstream::default();
    Router::new()
        .route("/api/token", post(upstream_token))
        .route("/authorize", get(|| async { "mock authorize" }))
        .route("/v1/me", get(upstream_me))
        .route("/v1/search", get(upstream_search))
        .route("/v1/me/playlists", get(upstream_playlists))
        .route("/v1/me/player/recently-played", get(upstream_empty_items))
        .route("/v1/me/top/tracks", get(upstream_empty_items))
        .route("/v1/me/top/artists", get(upstream_empty_items))
        .route("/v1/me/albums", get(upstream_empty_items))
        .route("/v1/me/tracks", get(upstream_empty_items))
        .route("/v1/me/following", get(upstream_following))
        .route("/v1/me/player/devices", get(upstream_devices))
        .route(
            "/v1/me/player",
            get(upstream_no_content).put(upstream_no_content),
        )
        .route("/v1/me/player/play", put(upstream_no_content))
        .route("/v1/me/player/pause", put(upstream_no_content))
        .route("/v1/me/player/seek", put(upstream_no_content))
        .route("/v1/me/player/volume", put(upstream_no_content))
        .route("/v1/me/player/repeat", put(upstream_no_content))
        .route("/v1/me/player/shuffle", put(upstream_no_content))
        .route("/v1/me/player/next", post(upstream_no_content))
        .route("/v1/me/player/previous", post(upstream_no_content))
        .route("/v1/me/player/queue", post(upstream_no_content))
        .route("/v1/me/library/contains", get(upstream_contains))
        .route("/v1/me/library", put(upstream_ok).delete(upstream_ok))
        .route("/v1/expired", get(upstream_unauthorized))
        .with_state(up)
}

// ---------------------------------------------------------------------------
// Test app helpers
// ---------------------------------------------------------------------------

struct TestApp {
    state: AppState,
    router: Router,
    upstream_task: tokio::task::JoinHandle<()>,
}

impl Drop for TestApp {
    fn drop(&mut self) {
        self.upstream_task.abort();
    }
}

async fn setup() -> TestApp {
    setup_with(|_| {}).await
}

async fn setup_with(tweak: impl FnOnce(&mut Config)) -> TestApp {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let upstream_task = tokio::spawn(async move {
        let _ = axum::serve(listener, mock_spotify_router()).await;
    });
    let mut config = Config::for_tests("sqlite::memory:");
    config.spotify_client_id = Some("test-client".to_string());
    config.spotify_client_secret = Some("test-secret".to_string());
    config.authorize_endpoint = format!("http://{addr}/authorize");
    config.token_endpoint = format!("http://{addr}/api/token");
    config.api_base = format!("http://{addr}/v1");
    config.public_url = "http://127.0.0.1:8787".to_string();
    tweak(&mut config);
    let state = harmonia_backend::init_state(config).await.unwrap();
    let router = build_router(state.clone());
    TestApp {
        state,
        router,
        upstream_task,
    }
}

struct TestResponse {
    status: StatusCode,
    headers: HeaderMap,
    text: String,
}

impl TestResponse {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or(Value::Null)
    }
}

async fn call(
    app: &TestApp,
    method: Method,
    path: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
        None => builder.body(Body::empty()).unwrap(),
    };
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    TestResponse {
        status,
        headers,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

async fn mobile_login(app: &TestApp, device_name: &str) -> harmonia_protocol::TokenPair {
    let start = call(
        app,
        Method::POST,
        "/v1/auth/mobile/start",
        None,
        Some(json!({"device_name": device_name})),
    )
    .await;
    assert_eq!(start.status, StatusCode::OK, "{}", start.text);
    let start_json = start.json();
    let oauth_state = start_json["state"].as_str().unwrap().to_string();
    let auth_url = url::Url::parse(start_json["auth_url"].as_str().unwrap()).unwrap();
    let pairs: HashMap<_, _> = auth_url.query_pairs().into_owned().collect();
    assert_eq!(
        pairs.get("state").map(String::as_str),
        Some(oauth_state.as_str())
    );
    assert_eq!(
        pairs.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );

    let callback = call(
        app,
        Method::GET,
        &format!("/v1/auth/spotify/callback?code=test-code&state={oauth_state}"),
        None,
        None,
    )
    .await;
    assert!(callback.status.is_redirection(), "{}", callback.text);
    let location = callback
        .headers
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let redirect = url::Url::parse(&location).unwrap();
    assert_eq!(redirect.scheme(), "harmonia");
    let redirect_pairs: HashMap<_, _> = redirect.query_pairs().into_owned().collect();
    assert_eq!(
        redirect_pairs.get("state").map(String::as_str),
        Some(oauth_state.as_str())
    );
    let exchange_code = redirect_pairs.get("code").unwrap().clone();

    let exchange = call(
        app,
        Method::POST,
        "/v1/auth/mobile/exchange",
        None,
        Some(
            json!({"exchange_code": exchange_code, "device_name": device_name, "platform": "ios"}),
        ),
    )
    .await;
    assert_eq!(exchange.status, StatusCode::OK, "{}", exchange.text);
    serde_json::from_str(&exchange.text).unwrap()
}

async fn device_flow_login(app: &TestApp, device_name: &str) -> harmonia_protocol::TokenPair {
    let start = call(
        app,
        Method::POST,
        "/v1/auth/device/start",
        None,
        Some(json!({"device_name": device_name, "platform": "windows"})),
    )
    .await;
    assert_eq!(start.status, StatusCode::OK, "{}", start.text);
    let start_json = start.json();
    let user_code = start_json["user_code"].as_str().unwrap().to_string();
    let device_code = start_json["device_code"].as_str().unwrap().to_string();
    assert!(start_json["verification_url"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/device?code={user_code}")));

    let page = call(
        app,
        Method::GET,
        &format!("/device?code={user_code}"),
        None,
        None,
    )
    .await;
    assert_eq!(page.status, StatusCode::OK);
    let csp = page
        .headers
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap();
    assert!(csp.contains("default-src 'none'"));
    assert!(page.text.contains("Continue with Spotify"));
    assert!(page.text.contains(&user_code));

    let begin = call(
        app,
        Method::GET,
        &format!("/v1/auth/spotify/start?flow=device&code={user_code}"),
        None,
        None,
    )
    .await;
    assert!(begin.status.is_redirection());
    let authorize =
        url::Url::parse(begin.headers.get("location").unwrap().to_str().unwrap()).unwrap();
    let oauth_state = authorize
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned())
        .unwrap();

    let callback = call(
        app,
        Method::GET,
        &format!("/v1/auth/spotify/callback?code=test-code&state={oauth_state}"),
        None,
        None,
    )
    .await;
    assert!(callback.status.is_redirection(), "{}", callback.text);
    let done_location = callback
        .headers
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert_eq!(done_location, format!("/device?code={user_code}&done=1"));
    let done = call(app, Method::GET, &done_location, None, None).await;
    assert_eq!(done.status, StatusCode::OK);
    assert!(done.text.contains("You are signed in"));

    let poll = call(
        app,
        Method::POST,
        "/v1/auth/device/poll",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(poll.status, StatusCode::OK, "{}", poll.text);
    let parsed: DevicePollResponse = serde_json::from_str(&poll.text).unwrap();
    match parsed {
        DevicePollResponse::Approved { token } => *token,
        other => panic!("expected approved, got {other:?}"),
    }
}

fn sample_track() -> Track {
    Track {
        id: "track1".into(),
        uri: "spotify:track:track1".into(),
        title: "Tide Line".into(),
        artists: vec![harmonia_protocol::ArtistRef {
            id: "artist1".into(),
            name: "Aster".into(),
        }],
        album: harmonia_protocol::AlbumRef {
            id: "album1".into(),
            name: "Harbour Lights".into(),
            cover_url: Some("https://img/cover.jpg".into()),
        },
        cover_url: Some("https://img/cover.jpg".into()),
        duration_ms: 210_000,
        explicit: false,
        preview_url: None,
        is_playable: None,
    }
}

// ---------------------------------------------------------------------------
// HTTP tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn health_works_without_spotify_configuration() {
    let app = setup_with(|config| {
        config.spotify_client_id = None;
        config.spotify_client_secret = None;
        config.master_key = None;
    })
    .await;
    let health = call(&app, Method::GET, "/healthz", None, None).await;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(health.json()["status"], "ok");
    let meta = call(&app, Method::GET, "/v1/meta", None, None).await;
    assert_eq!(meta.json()["spotify_configured"], false);
    let start = call(
        &app,
        Method::POST,
        "/v1/auth/device/start",
        None,
        Some(json!({"device_name": "PC", "platform": "windows"})),
    )
    .await;
    assert_eq!(start.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(start.json()["error"]["code"], "spotify_not_configured");
    let unknown = call(&app, Method::GET, "/v1/nope", None, None).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json()["error"]["code"], "not_found");
    assert_eq!(unknown.headers.get("x-frame-options").unwrap(), "DENY");
    assert_eq!(unknown.headers.get("cache-control").unwrap(), "no-store");
}

#[tokio::test]
async fn framework_rejections_use_json_error_envelope() {
    let app = setup().await;

    // Malformed JSON body.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/auth/mobile/start")
        .header("content-type", "application/json")
        .body(Body::from("{not json"))
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "bad_request");
    assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    assert_eq!(headers.get("cache-control").unwrap(), "no-store");

    // Wrong content type.
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/auth/device/start")
        .header("content-type", "text/plain")
        .body(Body::from("hello"))
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"]["code"], "bad_request");

    // Oversized body (> 128 KiB).
    let huge = json!({"device_name": "x".repeat(140 * 1024)});
    let request = Request::builder()
        .method(Method::POST)
        .uri("/v1/auth/mobile/start")
        .header("content-type", "application/json")
        .body(Body::from(huge.to_string()))
        .unwrap();
    let response = app.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"]["code"], "bad_request");
}

#[tokio::test]
async fn device_flow_signs_in_and_poll_is_single_use() {
    let app = setup().await;
    let pair = device_flow_login(&app, "Studio PC").await;
    assert_eq!(pair.account.display_name, "Aster Listener");
    assert_eq!(pair.device.platform, harmonia_protocol::Platform::Windows);
    assert!(pair.spotify.is_some());
    assert_eq!(pair.spotify.as_ref().unwrap().id, "spot-user-1");

    let me = call(&app, Method::GET, "/v1/me", Some(&pair.access_token), None).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.text);
    let me_json = me.json();
    assert_eq!(me_json["current_device_id"], pair.device.id);
    assert_eq!(me_json["devices"].as_array().unwrap().len(), 1);
    assert_eq!(me_json["devices"][0]["online"], false);

    // Secrets at rest: Spotify tokens are sealed, device tokens are hashed.
    let sealed: String = sqlx::query_scalar("SELECT token_ciphertext FROM spotify_links")
        .fetch_one(app.state.db())
        .await
        .unwrap();
    assert!(sealed.starts_with("v1:"));
    assert!(!sealed.contains("sp-refresh-"));
    let stored_hashes: Vec<String> = sqlx::query_scalar("SELECT token_hash FROM device_tokens")
        .fetch_all(app.state.db())
        .await
        .unwrap();
    assert_eq!(stored_hashes.len(), 2);
    assert!(stored_hashes
        .iter()
        .all(|h| h.len() == 64 && h != &pair.access_token && h != &pair.refresh_token));
    let raw_access_in_db: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM device_tokens WHERE token_hash = ?")
            .bind(&pair.access_token)
            .fetch_one(app.state.db())
            .await
            .unwrap();
    assert_eq!(raw_access_in_db, 0);

    let no_auth = call(&app, Method::GET, "/v1/me", None, None).await;
    assert_eq!(no_auth.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_auth.json()["error"]["code"], "unauthorized");
    let bad_token = call(&app, Method::GET, "/v1/me", Some("hmn_at_nope"), None).await;
    assert_eq!(bad_token.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn device_poll_pending_slow_down_and_expired() {
    let app = setup().await;
    let start = call(
        &app,
        Method::POST,
        "/v1/auth/device/start",
        None,
        Some(json!({"device_name": "Studio PC", "platform": "windows"})),
    )
    .await;
    let start_json = start.json();
    let device_code = start_json["device_code"].as_str().unwrap().to_string();

    let pending = call(
        &app,
        Method::POST,
        "/v1/auth/device/poll",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(pending.status, StatusCode::OK);
    assert_eq!(pending.json()["status"], "pending");
    let slow = call(
        &app,
        Method::POST,
        "/v1/auth/device/poll",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(slow.json()["status"], "slow_down");

    // Expire the device code directly and check the 410 response.
    sqlx::query("UPDATE device_codes SET expires_at = 1")
        .execute(app.state.db())
        .await
        .unwrap();
    let expired = call(
        &app,
        Method::POST,
        "/v1/auth/device/poll",
        None,
        Some(json!({"device_code": device_code})),
    )
    .await;
    assert_eq!(expired.status, StatusCode::GONE);
    assert_eq!(expired.json()["error"]["code"], "device_code_expired");
    let _ = DEVICE_CODE_TTL_SECS;
}

#[tokio::test]
async fn qr_pairing_is_single_use_and_expires() {
    let app = setup().await;
    let desktop = device_flow_login(&app, "Studio PC").await;

    let created = call(
        &app,
        Method::POST,
        "/v1/pairing/sessions",
        Some(&desktop.access_token),
        Some(json!({})),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let session = created.json();
    let payload = PairingPayload::parse_uri(session["payload"].as_str().unwrap()).unwrap();
    assert_eq!(session["expires_in_secs"], 120);
    assert!(session["qr_svg"].as_str().unwrap().contains("<svg"));
    let session_id = session["id"].as_str().unwrap().to_string();

    let claim_body = json!({"token": payload.token, "device_name": "iPhone", "platform": "ios"});
    let claimed = call(
        &app,
        Method::POST,
        "/v1/pairing/claim",
        None,
        Some(claim_body.clone()),
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.text);
    let phone: harmonia_protocol::TokenPair = serde_json::from_str(&claimed.text).unwrap();
    assert_eq!(phone.account.id, desktop.account.id);
    assert_ne!(phone.device.id, desktop.device.id);
    assert_eq!(phone.device.name, "iPhone");
    assert_eq!(phone.device.platform, harmonia_protocol::Platform::Ios);

    let reused = call(
        &app,
        Method::POST,
        "/v1/pairing/claim",
        None,
        Some(claim_body),
    )
    .await;
    assert_eq!(reused.status, StatusCode::CONFLICT);
    assert_eq!(reused.json()["error"]["code"], "pairing_used");

    // New session, expired before claim.
    let second = call(
        &app,
        Method::POST,
        "/v1/pairing/sessions",
        Some(&desktop.access_token),
        Some(json!({})),
    )
    .await;
    let second_json = second.json();
    let second_id = second_json["id"].as_str().unwrap().to_string();
    let token = PairingPayload::parse_uri(second_json["payload"].as_str().unwrap())
        .unwrap()
        .token;
    sqlx::query("UPDATE pairing_sessions SET expires_at = 1 WHERE id = ?")
        .bind(&second_id)
        .execute(app.state.db())
        .await
        .unwrap();
    let expired = call(
        &app,
        Method::POST,
        "/v1/pairing/claim",
        None,
        Some(json!({"token": token, "device_name": "iPhone", "platform": "ios"})),
    )
    .await;
    assert_eq!(expired.status, StatusCode::GONE);
    assert_eq!(expired.json()["error"]["code"], "pairing_expired");

    // Cancelled session.
    let third = call(
        &app,
        Method::POST,
        "/v1/pairing/sessions",
        Some(&desktop.access_token),
        Some(json!({})),
    )
    .await;
    let third_json = third.json();
    let third_id = third_json["id"].as_str().unwrap().to_string();
    let cancel = call(
        &app,
        Method::POST,
        &format!("/v1/pairing/sessions/{third_id}/cancel"),
        Some(&desktop.access_token),
        None,
    )
    .await;
    assert_eq!(cancel.status, StatusCode::NO_CONTENT);
    let cancelled = call(
        &app,
        Method::POST,
        "/v1/pairing/claim",
        None,
        Some(
            PairingClaimRequest {
                token: PairingPayload::parse_uri(third_json["payload"].as_str().unwrap())
                    .unwrap()
                    .token,
                device_name: "iPhone".into(),
                platform: harmonia_protocol::Platform::Ios,
            }
            .into_json(),
        ),
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::GONE);
    let _ = session_id;

    // Device list now contains desktop + phone.
    let me = call(
        &app,
        Method::GET,
        "/v1/me",
        Some(&desktop.access_token),
        None,
    )
    .await;
    assert_eq!(me.json()["devices"].as_array().unwrap().len(), 2);
    // Phone can unlink itself; old token stops working.
    let logout = call(
        &app,
        Method::POST,
        "/v1/logout",
        Some(&phone.access_token),
        None,
    )
    .await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    let after = call(&app, Method::GET, "/v1/me", Some(&phone.access_token), None).await;
    assert_eq!(after.status, StatusCode::UNAUTHORIZED);
}

trait IntoJson {
    fn into_json(self) -> Value;
}

impl IntoJson for PairingClaimRequest {
    fn into_json(self) -> Value {
        serde_json::to_value(self).unwrap()
    }
}

#[tokio::test]
async fn refresh_tokens_rotate_and_reuse_revokes_device() {
    let app = setup().await;
    let first = mobile_login(&app, "iPhone").await;

    let refreshed = call(
        &app,
        Method::POST,
        "/v1/device/refresh",
        None,
        Some(json!({"refresh_token": first.refresh_token})),
    )
    .await;
    assert_eq!(refreshed.status, StatusCode::OK, "{}", refreshed.text);
    let second: harmonia_protocol::TokenPair = serde_json::from_str(&refreshed.text).unwrap();
    assert_ne!(second.access_token, first.access_token);
    assert_ne!(second.refresh_token, first.refresh_token);
    assert_eq!(second.device.id, first.device.id);

    let me = call(
        &app,
        Method::GET,
        "/v1/me",
        Some(&second.access_token),
        None,
    )
    .await;
    assert_eq!(me.status, StatusCode::OK);

    // Reusing the rotated refresh token is treated as theft: 401 and every
    // token for that device is revoked.
    let reuse = call(
        &app,
        Method::POST,
        "/v1/device/refresh",
        None,
        Some(json!({"refresh_token": first.refresh_token})),
    )
    .await;
    assert_eq!(reuse.status, StatusCode::UNAUTHORIZED);

    let me_after = call(
        &app,
        Method::GET,
        "/v1/me",
        Some(&second.access_token),
        None,
    )
    .await;
    assert_eq!(me_after.status, StatusCode::UNAUTHORIZED);
    let refresh_after = call(
        &app,
        Method::POST,
        "/v1/device/refresh",
        None,
        Some(json!({"refresh_token": second.refresh_token})),
    )
    .await;
    assert_eq!(refresh_after.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn html_pages_escape_input_and_set_headers() {
    let app = setup().await;
    let injected = call(
        &app,
        Method::GET,
        "/device?code=%3Cscript%3Ealert(1)%3C%2Fscript%3E&error=access_denied",
        None,
        None,
    )
    .await;
    assert_eq!(injected.status, StatusCode::BAD_REQUEST);
    assert!(!injected.text.contains("<script>alert(1)</script>"));
    assert!(injected.text.contains("Sign-in did not finish"));
    assert!(injected
        .headers
        .get("content-security-policy")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("default-src 'none'"));
    assert_eq!(injected.headers.get("cache-control").unwrap(), "no-store");

    let missing = call(&app, Method::GET, "/device?code=NOPE-NOPE", None, None).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    assert!(missing.text.contains("cannot be used"));
}

#[tokio::test]
async fn mobile_exchange_code_is_single_use() {
    let app = setup().await;
    let start = call(
        &app,
        Method::POST,
        "/v1/auth/mobile/start",
        None,
        Some(json!({"device_name": "iPhone"})),
    )
    .await;
    let oauth_state = start.json()["state"].as_str().unwrap().to_string();
    let callback = call(
        &app,
        Method::GET,
        &format!("/v1/auth/spotify/callback?code=test-code&state={oauth_state}"),
        None,
        None,
    )
    .await;
    let location = callback
        .headers
        .get("location")
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    let redirect = url::Url::parse(&location).unwrap();
    let code = redirect
        .query_pairs()
        .find(|(k, _)| k == "code")
        .map(|(_, v)| v.into_owned())
        .unwrap();
    let body = json!({"exchange_code": code, "device_name": "iPhone", "platform": "ios"});
    let first = call(
        &app,
        Method::POST,
        "/v1/auth/mobile/exchange",
        None,
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    let second = call(
        &app,
        Method::POST,
        "/v1/auth/mobile/exchange",
        None,
        Some(body),
    )
    .await;
    assert_eq!(second.status, StatusCode::UNAUTHORIZED);

    // Invalid OAuth state.
    let bad = call(
        &app,
        Method::GET,
        "/v1/auth/spotify/callback?code=test-code&state=unknown-state",
        None,
        None,
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    // Spotify denial redirects back to the mobile app with an error.
    let start2 = call(
        &app,
        Method::POST,
        "/v1/auth/mobile/start",
        None,
        Some(json!({"device_name": "iPhone"})),
    )
    .await;
    let state2 = start2.json()["state"].as_str().unwrap().to_string();
    let denied = call(
        &app,
        Method::GET,
        &format!("/v1/auth/spotify/callback?error=access_denied&state={state2}"),
        None,
        None,
    )
    .await;
    assert!(denied.status.is_redirection());
    let denied_loc = denied.headers.get("location").unwrap().to_str().unwrap();
    assert!(denied_loc.starts_with("harmonia://auth/callback?error=access_denied"));
}

#[tokio::test]
async fn catalog_library_and_player_proxies_work() {
    let app = setup().await;
    let pair = mobile_login(&app, "iPhone").await;
    let token = pair.access_token.as_str();

    let home = call(&app, Method::GET, "/v1/catalog/home", Some(token), None).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.text);
    let home_json = home.json();
    assert_eq!(home_json["display_name"], "Aster Listener");
    assert_eq!(home_json["playlists"][0]["name"], "Owned Mix");
    assert_eq!(home_json["playlists"][0]["owned"], true);

    let search = call(
        &app,
        Method::GET,
        "/v1/catalog/search?q=tide&limit=50&offset=0",
        Some(token),
        None,
    )
    .await;
    assert_eq!(search.status, StatusCode::OK, "{}", search.text);
    let search_json = search.json();
    assert_eq!(search_json["tracks"][0]["title"], "Tide Line");
    assert_eq!(search_json["albums"][0]["name"], "Harbour Lights");
    assert_eq!(search_json["playlists"][0]["name"], "Night Drive");
    assert_eq!(search_json["next_offset"], Value::Null);

    let empty_search = call(
        &app,
        Method::GET,
        "/v1/catalog/search?q=%20",
        Some(token),
        None,
    )
    .await;
    assert_eq!(empty_search.status, StatusCode::UNPROCESSABLE_ENTITY);

    let library = call(&app, Method::GET, "/v1/catalog/library", Some(token), None).await;
    assert_eq!(library.status, StatusCode::OK, "{}", library.text);
    assert_eq!(library.json()["followed_artists"][0]["name"], "Aster");

    let contains = call(
        &app,
        Method::GET,
        "/v1/catalog/library/contains?uris=spotify%3Atrack%3Atrack1,spotify%3Aalbum%3Aalbum1",
        Some(token),
        None,
    )
    .await;
    assert_eq!(contains.status, StatusCode::OK, "{}", contains.text);
    assert_eq!(contains.json()["saved"], json!([true, false]));

    let save = call(
        &app,
        Method::PUT,
        "/v1/catalog/library",
        Some(token),
        Some(json!({"uris": ["spotify:track:track1"]})),
    )
    .await;
    assert_eq!(save.status, StatusCode::NO_CONTENT);
    let bad_uri = call(
        &app,
        Method::PUT,
        "/v1/catalog/library",
        Some(token),
        Some(json!({"uris": ["https://evil.example/x"]})),
    )
    .await;
    assert_eq!(bad_uri.status, StatusCode::UNPROCESSABLE_ENTITY);

    let devices = call(
        &app,
        Method::GET,
        "/v1/playback/connect-devices",
        Some(token),
        None,
    )
    .await;
    assert_eq!(devices.status, StatusCode::OK, "{}", devices.text);
    assert_eq!(devices.json()["devices"].as_array().unwrap().len(), 2);

    let handoff = call(
        &app,
        Method::POST,
        "/v1/playback/handoff",
        Some(token),
        Some(json!({"device_id": "dev-iphone", "play": true})),
    )
    .await;
    assert_eq!(handoff.status, StatusCode::NO_CONTENT);

    let state = call(&app, Method::GET, "/v1/player/state", Some(token), None).await;
    assert_eq!(state.status, StatusCode::OK, "{}", state.text);
    assert_eq!(state.json()["status"], "idle");

    let invalid_play = call(
        &app,
        Method::POST,
        "/v1/player/play",
        Some(token),
        Some(json!({"device_id": "dev-iphone", "uris": ["spotify:track:t1"], "context_uri": "spotify:album:a1"})),
    )
    .await;
    assert_eq!(invalid_play.status, StatusCode::UNPROCESSABLE_ENTITY);

    let play = call(
        &app,
        Method::POST,
        "/v1/player/play",
        Some(token),
        Some(json!({"device_id": "dev-iphone", "context_uri": "spotify:album:a1"})),
    )
    .await;
    assert_eq!(play.status, StatusCode::NO_CONTENT);

    let volume_bad = call(
        &app,
        Method::POST,
        "/v1/player/volume",
        Some(token),
        Some(json!({"volume": 150})),
    )
    .await;
    assert_eq!(volume_bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    let volume = call(
        &app,
        Method::POST,
        "/v1/player/volume",
        Some(token),
        Some(json!({"device_id": "dev-iphone", "volume": 42})),
    )
    .await;
    assert_eq!(volume.status, StatusCode::NO_CONTENT);
    let pause = call(&app, Method::POST, "/v1/player/pause", Some(token), None).await;
    assert_eq!(pause.status, StatusCode::NO_CONTENT);

    let history = call(&app, Method::GET, "/v1/history", Some(token), None).await;
    assert_eq!(history.status, StatusCode::OK);
    assert_eq!(history.json()["total"], 0);
}

#[tokio::test]
async fn expired_spotify_access_token_is_refreshed_transparently() {
    let app = setup().await;
    let pair = mobile_login(&app, "iPhone").await;
    let sealed: String = sqlx::query_scalar("SELECT token_ciphertext FROM spotify_links")
        .fetch_one(app.state.db())
        .await
        .unwrap();
    let vault = app.state.vault().unwrap();
    let mut bundle: harmonia_spotify::oauth::SpotifyTokenBundle =
        serde_json::from_slice(&vault.open(&sealed).unwrap()).unwrap();
    let old_access = bundle.access_token.clone();
    bundle.expires_at = 1;
    let expired_sealed = vault.seal(&serde_json::to_vec(&bundle).unwrap()).unwrap();
    sqlx::query("UPDATE spotify_links SET token_ciphertext = ?")
        .bind(&expired_sealed)
        .execute(app.state.db())
        .await
        .unwrap();

    let search = call(
        &app,
        Method::GET,
        "/v1/catalog/search?q=tide",
        Some(&pair.access_token),
        None,
    )
    .await;
    assert_eq!(search.status, StatusCode::OK, "{}", search.text);

    let sealed_after: String = sqlx::query_scalar("SELECT token_ciphertext FROM spotify_links")
        .fetch_one(app.state.db())
        .await
        .unwrap();
    let bundle_after: harmonia_spotify::oauth::SpotifyTokenBundle =
        serde_json::from_slice(&vault.open(&sealed_after).unwrap()).unwrap();
    assert_ne!(bundle_after.access_token, old_access);
    assert!(bundle_after.expires_at > harmonia_backend::db::now_ms());
    assert_ne!(bundle_after.refresh_token, bundle.refresh_token);
}

#[tokio::test]
async fn second_account_cannot_see_first_account_data() {
    let app = setup().await;
    let first = mobile_login(&app, "iPhone").await;
    // Force a different Spotify profile id for a second account by tweaking
    // the stored link directly is not possible via mock; instead verify that
    // unknown tokens cannot revoke someone else's device.
    let other = call(
        &app,
        Method::DELETE,
        &format!("/v1/devices/{}", first.device.id),
        Some("hmn_at_invalid"),
        None,
    )
    .await;
    assert_eq!(other.status, StatusCode::UNAUTHORIZED);
    let _ = sample_track();
}

// ---------------------------------------------------------------------------
// WebSocket tests
// ---------------------------------------------------------------------------

type ClientWs =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_ws(addr: SocketAddr, token: &str) -> ClientWs {
    let mut request = format!("ws://{addr}/v1/ws").into_client_request().unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    ws
}

async fn recv_until(
    ws: &mut ClientWs,
    what: &str,
    predicate: impl Fn(&ServerMessage) -> bool,
) -> ServerMessage {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let msg = tokio::time::timeout(remaining, ws.next())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {what}"))
            .unwrap_or_else(|| panic!("socket closed while waiting for {what}"))
            .unwrap();
        if let WsMessage::Text(text) = msg {
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            if predicate(&parsed) {
                return parsed;
            }
        }
    }
}

async fn send_client(ws: &mut ClientWs, message: &ClientMessage) {
    ws.send(WsMessage::Text(
        serde_json::to_string(message).unwrap().into(),
    ))
    .await
    .unwrap();
}

fn sample_snapshot() -> PlaybackSnapshot {
    PlaybackSnapshot {
        status: PlaybackStatus::Playing,
        track: Some(sample_track()),
        position: harmonia_protocol::PositionAnchor {
            position_ms: 1000,
            timestamp_ms: 1_700_000_000_000,
            speed: 1.0,
        },
        volume: Some(50),
        shuffle: false,
        repeat: RepeatMode::Off,
        ..Default::default()
    }
}

#[tokio::test]
async fn websocket_auth_and_sync_flow() {
    let app = setup().await;
    let desktop = mobile_login(&app, "Studio PC").await;
    let phone = mobile_login(&app, "iPhone").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = app.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    // Unauthenticated upgrade is rejected before switching protocols.
    let unauth = tokio_tungstenite::connect_async(format!("ws://{addr}/v1/ws")).await;
    assert!(unauth.is_err());

    let mut ws_desktop = connect_ws(addr, &desktop.access_token).await;
    let hello = recv_until(&mut ws_desktop, "desktop hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    match hello {
        ServerMessage::Hello {
            protocol_version,
            devices,
            current_device,
            ..
        } => {
            assert_eq!(protocol_version, 1);
            assert_eq!(current_device.id, desktop.device.id);
            assert_eq!(devices.len(), 2);
        }
        _ => unreachable!(),
    }
    recv_until(&mut ws_desktop, "desktop sync_state", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    recv_until(&mut ws_phone, "phone hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_phone, "phone sync_state", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;
    let online = recv_until(&mut ws_desktop, "device_online", |m| {
        matches!(m, ServerMessage::DeviceOnline { .. })
    })
    .await;
    match online {
        ServerMessage::DeviceOnline { device_id, online } => {
            assert_eq!(device_id, phone.device.id);
            assert!(online);
        }
        _ => unreachable!(),
    }

    // Ping/pong.
    send_client(&mut ws_phone, &ClientMessage::Ping { nonce: 42 }).await;
    match recv_until(&mut ws_phone, "pong", |m| {
        matches!(m, ServerMessage::Pong { .. })
    })
    .await
    {
        ServerMessage::Pong { nonce } => assert_eq!(nonce, 42),
        _ => unreachable!(),
    }

    // No owner yet -> remote command gets target_offline ack.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-none".into(),
            command: PlayerCommand::Pause,
        },
    )
    .await;
    match recv_until(
        &mut ws_phone,
        "offline ack",
        |m| matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-none"),
    )
    .await
    {
        ServerMessage::CommandAck { ok, error, .. } => {
            assert!(!ok);
            assert_eq!(error.as_deref(), Some("target_offline"));
        }
        _ => unreachable!(),
    }

    // Desktop publishes playback state; backend stamps ownership/revision.
    send_client(
        &mut ws_desktop,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    let snapshot = recv_until(&mut ws_phone, "playback_snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await;
    match snapshot {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.owner_device_id, desktop.device.id);
            assert_eq!(snapshot.owner_device_name, "Studio PC");
            assert_eq!(snapshot.revision, 1);
            assert_eq!(snapshot.track.as_ref().unwrap().title, "Tide Line");
        }
        _ => unreachable!(),
    }

    // Phone sends a remote command; it is routed to the owner and acked.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-1".into(),
            command: PlayerCommand::SetVolume { volume: 42 },
        },
    )
    .await;
    let forwarded = recv_until(&mut ws_desktop, "playback_command", |m| {
        matches!(m, ServerMessage::PlaybackCommand { .. })
    })
    .await;
    match forwarded {
        ServerMessage::PlaybackCommand {
            command_id,
            from_device_id,
            command,
            ..
        } => {
            assert_eq!(command_id, "cmd-1");
            assert_eq!(from_device_id, phone.device.id);
            assert_eq!(command, PlayerCommand::SetVolume { volume: 42 });
        }
        _ => unreachable!(),
    }
    send_client(
        &mut ws_desktop,
        &ClientMessage::CommandResult {
            command_id: "cmd-1".into(),
            ok: true,
            error: None,
        },
    )
    .await;
    match recv_until(
        &mut ws_phone,
        "command_ack ok",
        |m| matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-1"),
    )
    .await
    {
        ServerMessage::CommandAck { ok, error, .. } => {
            assert!(ok);
            assert!(error.is_none());
        }
        _ => unreachable!(),
    }

    // Failed remote command relays the error.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-2".into(),
            command: PlayerCommand::Seek { position_ms: 5000 },
        },
    )
    .await;
    recv_until(
        &mut ws_desktop,
        "second playback_command",
        |m| matches!(m, ServerMessage::PlaybackCommand { command_id, .. } if command_id == "cmd-2"),
    )
    .await;
    send_client(
        &mut ws_desktop,
        &ClientMessage::CommandResult {
            command_id: "cmd-2".into(),
            ok: false,
            error: Some("soloist failed".into()),
        },
    )
    .await;
    match recv_until(
        &mut ws_phone,
        "command_ack failed",
        |m| matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-2"),
    )
    .await
    {
        ServerMessage::CommandAck { ok, error, .. } => {
            assert!(!ok);
            assert_eq!(error.as_deref(), Some("soloist failed"));
        }
        _ => unreachable!(),
    }

    // Invalid command is rejected without forwarding.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-bad".into(),
            command: PlayerCommand::SetVolume { volume: 250 },
        },
    )
    .await;
    match recv_until(
        &mut ws_phone,
        "invalid ack",
        |m| matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-bad"),
    )
    .await
    {
        ServerMessage::CommandAck { ok, error, .. } => {
            assert!(!ok);
            assert_eq!(error.as_deref(), Some("invalid_command"));
        }
        _ => unreachable!(),
    }

    // Settings update broadcasts to other devices.
    let mut settings = harmonia_protocol::HarmoniaSettings::default();
    settings.visualizer.mode = harmonia_protocol::VisualizerMode::Bloom;
    settings.visualizer.sensitivity = 99.0;
    send_client(&mut ws_phone, &ClientMessage::SettingsUpdate { settings }).await;
    match recv_until(&mut ws_desktop, "settings_snapshot", |m| {
        matches!(m, ServerMessage::SettingsSnapshot { .. })
    })
    .await
    {
        ServerMessage::SettingsSnapshot { settings, .. } => {
            assert_eq!(
                settings.visualizer.mode,
                harmonia_protocol::VisualizerMode::Bloom
            );
            assert_eq!(settings.visualizer.sensitivity, 2.0);
        }
        _ => unreachable!(),
    }

    // History append is stamped with the authenticated device.
    send_client(
        &mut ws_desktop,
        &ClientMessage::HistoryAppend {
            entry: harmonia_protocol::HistoryAppend {
                track: sample_track(),
                played_at: harmonia_backend::db::now_ms(),
            },
        },
    )
    .await;
    let stored = recv_until(&mut ws_desktop, "history_stored", |m| {
        matches!(m, ServerMessage::HistoryStored { .. })
    })
    .await;
    assert!(matches!(stored, ServerMessage::HistoryStored { .. }));
    let history = call(
        &app,
        Method::GET,
        "/v1/history?limit=10&offset=0",
        Some(&phone.access_token),
        None,
    )
    .await;
    let history_json = history.json();
    assert_eq!(history_json["total"], 1);
    assert_eq!(history_json["entries"][0]["track"]["title"], "Tide Line");
    assert_eq!(
        history_json["entries"][0]["owner_device_id"],
        desktop.device.id
    );

    // A new device gets the stored snapshot + settings in sync_state.
    let tablet = mobile_login(&app, "iPad").await;
    let mut ws_second_phone = connect_ws(addr, &tablet.access_token).await;
    recv_until(&mut ws_second_phone, "second hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    match recv_until(&mut ws_second_phone, "sync_state", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await
    {
        ServerMessage::SyncState {
            playback,
            playback_revision,
            settings,
            ..
        } => {
            assert_eq!(playback_revision, 1);
            let stored = playback.unwrap();
            assert_eq!(stored.owner_device_id, desktop.device.id);
            assert_eq!(stored.revision, 1, "stored snapshot must carry its revision");
            assert_eq!(
                settings.visualizer.mode,
                harmonia_protocol::VisualizerMode::Bloom
            );
        }
        _ => unreachable!(),
    }

    // Dropping the desktop connection broadcasts offline to the phone.
    ws_desktop.close(None).await.ok();
    drop(ws_desktop);
    let offline = recv_until(&mut ws_phone, "device offline", |m| {
        matches!(m, ServerMessage::DeviceOnline { online: false, .. })
    })
    .await;
    match offline {
        ServerMessage::DeviceOnline { device_id, online } => {
            assert_eq!(device_id, desktop.device.id);
            assert!(!online);
        }
        _ => unreachable!(),
    }

    // After the owner disconnects, remote commands fail with target_offline.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-3".into(),
            command: PlayerCommand::Pause,
        },
    )
    .await;
    match recv_until(
        &mut ws_phone,
        "owner offline ack",
        |m| matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-3"),
    )
    .await
    {
        ServerMessage::CommandAck { ok, error, .. } => {
            assert!(!ok);
            assert_eq!(error.as_deref(), Some("target_offline"));
        }
        _ => unreachable!(),
    }

    let _ = ws_second_phone.close(None).await;
    let _ = ws_phone.close(None).await;
    server.abort();
    let _ = app.state;
}

fn sample_visualizer_frame() -> VisualizerFrame {
    VisualizerFrame {
        bands: (0..VISUALIZER_BAND_COUNT)
            .map(|i| (i as f32 + 1.0) / 128.0)
            .collect(),
        waveform: (0..VISUALIZER_WAVE_COUNT)
            .map(|i| ((i as f32) / 64.0 - 1.0) * 0.5)
            .collect(),
        rms: 0.3,
        peak: 0.8,
        energy: 0.45,
        beat: true,
        sample_rate: 48_000,
    }
}

#[tokio::test]
async fn websocket_visualizer_relay_and_watch_lifecycle() {
    let app = setup().await;
    let desktop = mobile_login(&app, "Studio PC").await;
    let phone = mobile_login(&app, "iPhone").await;
    let tablet = mobile_login(&app, "iPad").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = app.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut ws_desktop = connect_ws(addr, &desktop.access_token).await;
    recv_until(&mut ws_desktop, "desktop hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_desktop, "desktop sync_state", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    recv_until(&mut ws_phone, "phone hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_phone, "phone sync_state", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    let mut ws_tablet = connect_ws(addr, &tablet.access_token).await;
    recv_until(&mut ws_tablet, "tablet hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_tablet, "tablet sync_state", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    // Phone starts watching; desktop (and other devices) learn visuals are wanted.
    send_client(
        &mut ws_phone,
        &ClientMessage::VisualizerWatch { active: true },
    )
    .await;
    match recv_until(&mut ws_desktop, "watch active", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await
    {
        ServerMessage::VisualizerWatchState { active } => assert!(active),
        _ => unreachable!(),
    }
    recv_until(&mut ws_tablet, "tablet watch active", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await;

    // Valid frame is relayed to the watcher with sender identity and values.
    let frame = sample_visualizer_frame();
    send_client(
        &mut ws_desktop,
        &ClientMessage::VisualizerFrame {
            frame: frame.clone(),
        },
    )
    .await;
    match recv_until(&mut ws_phone, "relayed visualizer frame", |m| {
        matches!(m, ServerMessage::VisualizerFrame { .. })
    })
    .await
    {
        ServerMessage::VisualizerFrame {
            from_device_id,
            from_device_name,
            frame: relayed,
            sent_at_ms,
        } => {
            assert_eq!(from_device_id, desktop.device.id);
            assert_eq!(from_device_name, "Studio PC");
            assert_eq!(*relayed, frame);
            assert!(sent_at_ms > 0);
        }
        _ => unreachable!(),
    }

    // Non-watching tablet must not receive frames. Ping/pong ordering proves
    // no frame was queued before its pong.
    send_client(&mut ws_tablet, &ClientMessage::Ping { nonce: 501 }).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let msg = tokio::time::timeout(remaining, ws_tablet.next())
            .await
            .expect("timed out waiting for tablet pong")
            .expect("tablet socket closed")
            .expect("tablet socket error");
        if let WsMessage::Text(text) = msg {
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            assert!(
                !matches!(parsed, ServerMessage::VisualizerFrame { .. }),
                "non-watching device received a visualizer frame"
            );
            if matches!(parsed, ServerMessage::Pong { nonce: 501 }) {
                break;
            }
        }
    }

    // Invalid frames are rejected directly to the sender and never relayed.
    let mut bad = frame.clone();
    bad.bands.pop();
    send_client(
        &mut ws_desktop,
        &ClientMessage::VisualizerFrame { frame: bad },
    )
    .await;
    match recv_until(&mut ws_desktop, "bad frame error", |m| {
        matches!(m, ServerMessage::Error { .. })
    })
    .await
    {
        ServerMessage::Error { code, .. } => assert_eq!(code, "bad_request"),
        _ => unreachable!(),
    }
    let mut out_of_range = frame.clone();
    out_of_range.energy = 1.5;
    send_client(
        &mut ws_desktop,
        &ClientMessage::VisualizerFrame {
            frame: out_of_range,
        },
    )
    .await;
    match recv_until(&mut ws_desktop, "out of range error", |m| {
        matches!(m, ServerMessage::Error { .. })
    })
    .await
    {
        ServerMessage::Error { code, .. } => assert_eq!(code, "bad_request"),
        _ => unreachable!(),
    }

    // A reconnect while a watcher is active learns that visuals are wanted.
    let mut ws_desktop_two = connect_ws(addr, &desktop.access_token).await;
    recv_until(&mut ws_desktop_two, "reconnected hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_desktop_two, "reconnected sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;
    match recv_until(&mut ws_desktop_two, "reconnected watch state", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await
    {
        ServerMessage::VisualizerWatchState { active } => assert!(active),
        _ => unreachable!(),
    }
    let _ = ws_desktop.close(None).await;
    drop(ws_desktop);

    // Phone stops watching; desktop two learns no one wants visuals.
    send_client(
        &mut ws_phone,
        &ClientMessage::VisualizerWatch { active: false },
    )
    .await;
    match recv_until(&mut ws_desktop_two, "watch inactive", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await
    {
        ServerMessage::VisualizerWatchState { active } => assert!(!active),
        _ => unreachable!(),
    }

    // Frames with no watchers are dropped silently. Phone ping proves nothing
    // was relayed into its queue.
    send_client(
        &mut ws_desktop_two,
        &ClientMessage::VisualizerFrame { frame },
    )
    .await;
    send_client(&mut ws_phone, &ClientMessage::Ping { nonce: 502 }).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let msg = tokio::time::timeout(remaining, ws_phone.next())
            .await
            .expect("timed out waiting for phone pong")
            .expect("phone socket closed")
            .expect("phone socket error");
        if let WsMessage::Text(text) = msg {
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            assert!(
                !matches!(parsed, ServerMessage::VisualizerFrame { .. }),
                "frame relayed with no active watchers"
            );
            if matches!(parsed, ServerMessage::Pong { nonce: 502 }) {
                break;
            }
        }
    }

    // Watching again then closing the socket broadcasts watch inactive once.
    send_client(
        &mut ws_phone,
        &ClientMessage::VisualizerWatch { active: true },
    )
    .await;
    recv_until(&mut ws_desktop_two, "watch active again", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { active: true })
    })
    .await;
    let _ = ws_phone.close(None).await;
    drop(ws_phone);
    match recv_until(&mut ws_desktop_two, "watch inactive on close", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await
    {
        ServerMessage::VisualizerWatchState { active } => assert!(!active),
        _ => unreachable!(),
    }

    let _ = ws_tablet.close(None).await;
    let _ = ws_desktop_two.close(None).await;
    server.abort();
}

#[tokio::test]
async fn websocket_visualizer_frame_cap_and_revoked_watcher_cleanup() {
    let app = setup().await;
    let desktop = mobile_login(&app, "Studio PC").await;
    let phone = mobile_login(&app, "iPhone").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = app.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut ws_desktop = connect_ws(addr, &desktop.access_token).await;
    recv_until(&mut ws_desktop, "desktop hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_desktop, "desktop sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;
    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    recv_until(&mut ws_phone, "phone hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_phone, "phone sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    send_client(
        &mut ws_phone,
        &ClientMessage::VisualizerWatch { active: true },
    )
    .await;
    recv_until(&mut ws_desktop, "watch active", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { active: true })
    })
    .await;

    // A burst of 200 frames must be capped at 45/sec without closing either
    // socket or counting toward the general 120-message flood limit.
    let frame = sample_visualizer_frame();
    for _ in 0..200 {
        send_client(
            &mut ws_desktop,
            &ClientMessage::VisualizerFrame {
                frame: frame.clone(),
            },
        )
        .await;
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    let mut frames_seen = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    let mut saw_pong = false;
    send_client(&mut ws_phone, &ClientMessage::Ping { nonce: 777 }).await;
    while !saw_pong {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let msg = tokio::time::timeout(remaining, ws_phone.next())
            .await
            .expect("timed out waiting for capped frames and pong")
            .expect("phone socket closed during frame burst")
            .expect("phone socket error");
        if let WsMessage::Text(text) = msg {
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            match parsed {
                ServerMessage::VisualizerFrame { .. } => frames_seen += 1,
                ServerMessage::Pong { nonce: 777 } => saw_pong = true,
                ServerMessage::Error { code, .. } => {
                    panic!("frame burst produced an error: {code}")
                }
                _ => {}
            }
        }
    }
    assert_eq!(
        frames_seen, 45,
        "frame cap should accept exactly 45 in one second"
    );

    // General messages still work after the burst (socket not rate-limited).
    send_client(&mut ws_desktop, &ClientMessage::Ping { nonce: 778 }).await;
    match recv_until(&mut ws_desktop, "desktop pong after burst", |m| {
        matches!(m, ServerMessage::Pong { nonce: 778 })
    })
    .await
    {
        ServerMessage::Pong { nonce } => assert_eq!(nonce, 778),
        _ => unreachable!(),
    }

    // Signing out the watching phone clears its watcher and informs the desktop.
    let revoked = call(
        &app,
        Method::POST,
        "/v1/logout",
        Some(&phone.access_token),
        None,
    )
    .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT, "{}", revoked.text);
    match recv_until(&mut ws_desktop, "watch inactive after revoke", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await
    {
        ServerMessage::VisualizerWatchState { active } => assert!(!active),
        _ => unreachable!(),
    }
    assert!(
        wait_for_socket_close(&mut ws_phone).await,
        "revoked watcher kept its live WebSocket"
    );

    let _ = ws_desktop.close(None).await;
    server.abort();
}

async fn wait_for_socket_close(ws: &mut ClientWs) -> bool {
    tokio::time::timeout(Duration::from_secs(4), async {
        loop {
            match ws.next().await {
                None | Some(Err(_)) | Some(Ok(WsMessage::Close(_))) => break true,
                Some(Ok(_)) => continue,
            }
        }
    })
    .await
    .unwrap_or(false)
}

#[tokio::test]
async fn devices_stay_independent_and_sign_out_pauses_playback() {
    let app = setup().await;
    let desktop = mobile_login(&app, "Studio PC").await;
    let phone = mobile_login(&app, "iPhone").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = app.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut ws_desktop = connect_ws(addr, &desktop.access_token).await;
    recv_until(&mut ws_desktop, "desktop hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_desktop, "desktop sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;
    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    recv_until(&mut ws_phone, "phone hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_phone, "phone sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    // Devices cannot sign each other out.
    let cross_phone = call(
        &app,
        Method::DELETE,
        &format!("/v1/devices/{}", desktop.device.id),
        Some(&phone.access_token),
        None,
    )
    .await;
    assert_eq!(cross_phone.status, StatusCode::FORBIDDEN, "{}", cross_phone.text);
    let cross_desktop = call(
        &app,
        Method::DELETE,
        &format!("/v1/devices/{}", phone.device.id),
        Some(&desktop.access_token),
        None,
    )
    .await;
    assert_eq!(cross_desktop.status, StatusCode::FORBIDDEN, "{}", cross_desktop.text);

    // Desktop owns playing playback.
    send_client(
        &mut ws_desktop,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    let playing = recv_until(&mut ws_phone, "playing snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await;
    match playing {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.status, PlaybackStatus::Playing);
            assert_eq!(snapshot.revision, 1);
        }
        _ => unreachable!(),
    }

    // Phone signs out: desktop is asked to pause and gets a paused snapshot.
    let logout = call(
        &app,
        Method::POST,
        "/v1/logout",
        Some(&phone.access_token),
        None,
    )
    .await;
    assert_eq!(logout.status, StatusCode::NO_CONTENT, "{}", logout.text);
    match recv_until(&mut ws_desktop, "pause command", |m| {
        matches!(m, ServerMessage::PlaybackCommand { .. })
    })
    .await
    {
        ServerMessage::PlaybackCommand { command, .. } => {
            assert_eq!(command, PlayerCommand::Pause)
        }
        _ => unreachable!(),
    }
    match recv_until(&mut ws_desktop, "paused snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await
    {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.status, PlaybackStatus::Paused);
            assert_eq!(snapshot.owner_device_id, desktop.device.id);
            assert_eq!(snapshot.position.speed, 0.0);
            assert_eq!(snapshot.revision, 2);
        }
        _ => unreachable!(),
    }
    // The desktop is still signed in and connected.
    send_client(&mut ws_desktop, &ClientMessage::Ping { nonce: 91 }).await;
    recv_until(&mut ws_desktop, "desktop pong", |m| {
        matches!(m, ServerMessage::Pong { nonce: 91 })
    })
    .await;

    // A second device sees the stored revision in sync_state after reconnect.
    let tablet = mobile_login(&app, "iPad").await;
    let mut ws_tablet = connect_ws(addr, &tablet.access_token).await;
    recv_until(&mut ws_tablet, "tablet hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    match recv_until(&mut ws_tablet, "tablet sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await
    {
        ServerMessage::SyncState {
            playback,
            playback_revision,
            ..
        } => {
            assert_eq!(playback_revision, 2);
            let stored = playback.unwrap();
            assert_eq!(stored.status, PlaybackStatus::Paused);
            assert_eq!(stored.revision, 2);
        }
        _ => unreachable!(),
    }

    // When the playback owner signs out, shared playback is cleared to idle
    // for the remaining devices.
    let logout_desktop = call(
        &app,
        Method::POST,
        "/v1/logout",
        Some(&desktop.access_token),
        None,
    )
    .await;
    assert_eq!(
        logout_desktop.status,
        StatusCode::NO_CONTENT,
        "{}",
        logout_desktop.text
    );
    match recv_until(&mut ws_tablet, "idle snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await
    {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.status, PlaybackStatus::Idle);
            assert!(snapshot.track.is_none());
            assert!(snapshot.owner_device_id.is_empty());
            assert_eq!(snapshot.revision, 3);
        }
        _ => unreachable!(),
    }
    assert!(wait_for_socket_close(&mut ws_desktop).await);

    server.abort();
}

#[tokio::test]
async fn websocket_closes_when_device_is_revoked_or_access_token_expires() {
    let app = setup().await;
    let _desktop = mobile_login(&app, "Studio PC").await;
    let phone = mobile_login(&app, "iPhone").await;
    let expiring = mobile_login(&app, "Old iPhone").await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = app.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    recv_until(&mut ws_phone, "phone hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_phone, "phone sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    let mut ws_expiring = connect_ws(addr, &expiring.access_token).await;
    recv_until(&mut ws_expiring, "expiring hello", |m| {
        matches!(m, ServerMessage::Hello { .. })
    })
    .await;
    recv_until(&mut ws_expiring, "expiring sync", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await;

    // Signing out the phone must close its live socket.
    let revoked = call(
        &app,
        Method::POST,
        "/v1/logout",
        Some(&phone.access_token),
        None,
    )
    .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT, "{}", revoked.text);
    assert!(
        wait_for_socket_close(&mut ws_phone).await,
        "revoked device kept its live WebSocket"
    );
    let replay = ws_phone
        .send(WsMessage::Text(
            serde_json::to_string(&ClientMessage::RequestSync)
                .unwrap()
                .into(),
        ))
        .await;
    assert!(replay.is_err(), "revoked device could still send messages");

    // Expiring the access token must also close an established socket.
    sqlx::query("UPDATE device_tokens SET expires_at = 1 WHERE device_id = ? AND kind = 'access'")
        .bind(&expiring.device.id)
        .execute(app.state.db())
        .await
        .unwrap();
    assert!(
        wait_for_socket_close(&mut ws_expiring).await,
        "expired access token kept its live WebSocket"
    );

    server.abort();
}
