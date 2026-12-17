//! HTTP-level tests against a local mock Spotify upstream.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, put};
use axum::{Json, Router};
use harmonia_spotify::api::{map_connect_device, SpotifyApi};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Default)]
struct MockState {
    search_limit: Arc<std::sync::Mutex<Option<String>>>,
    library_calls: Arc<AtomicUsize>,
    play_queries: Arc<std::sync::Mutex<Vec<String>>>,
}

async fn search_handler(
    State(state): State<MockState>,
    Query(q): Query<HashMap<String, String>>,
) -> Json<Value> {
    *state.search_limit.lock().unwrap() = q.get("limit").cloned();
    Json(json!({
        "tracks": {
            "items": [
                {
                    "id": "t1", "uri": "spotify:track:t1", "name": "Tide Line",
                    "artists": [{"id": "a1", "name": "Aster"}],
                    "album": {"id": "al1", "name": "Harbour Lights", "images": [{"url": "https://img/t1.jpg"}]},
                    "duration_ms": 210000, "explicit": false, "type": "track"
                },
                {
                    "id": "t2", "uri": "spotify:track:t2", "name": "Second",
                    "artists": [], "album": {"id": "al2", "name": "Two"},
                    "duration_ms": 1000, "type": "track"
                }
            ],
            "next": "https://api.spotify.com/v1/search?offset=2&limit=10"
        },
        "albums": {"items": [{"id": "al1", "name": "Harbour Lights", "artists": [], "images": [], "release_date": "2026-01-01", "total_tracks": 8}], "next": null},
        "artists": {"items": [{"id": "a1", "name": "Aster", "images": [], "genres": ["dream pop"]}], "next": null},
        "playlists": {"items": [], "next": null}
    }))
}

async fn library_put_handler(
    State(state): State<MockState>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    state.library_calls.fetch_add(1, Ordering::SeqCst);
    // Simulate a deployment that only accepts `uris` as a query parameter.
    if q.contains_key("uris") {
        StatusCode::OK.into_response()
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": {"message": "uris required"}})),
        )
            .into_response()
    }
}

async fn library_contains_handler(Query(q): Query<HashMap<String, String>>) -> Json<Vec<bool>> {
    let count = q.get("uris").map(|v| v.split(',').count()).unwrap_or(0);
    Json((0..count).map(|i| i % 2 == 0).collect())
}

async fn devices_handler() -> Json<Value> {
    Json(json!({"devices": [
        {"id": "dev1", "name": "Studio PC", "type": "computer", "is_active": true, "is_private_session": false, "is_restricted": false, "volume_percent": 63},
        {"id": "phone", "name": "iPhone", "type": "smartphone", "is_active": false, "is_private_session": false, "is_restricted": false, "volume_percent": 100}
    ]}))
}

async fn play_handler(
    State(state): State<MockState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    assert_eq!(
        headers.get("authorization").and_then(|v| v.to_str().ok()),
        Some("Bearer access-token")
    );
    assert_eq!(q.get("device_id").map(String::as_str), Some("phone"));
    assert_eq!(body["context"]["uri"], "spotify:playlist:p1");
    state
        .play_queries
        .lock()
        .unwrap()
        .push(q.get("device_id").cloned().unwrap_or_default());
    StatusCode::NO_CONTENT
}

async fn forbidden_handler() -> impl IntoResponse {
    (
        StatusCode::FORBIDDEN,
        Json(
            json!({"error": {"status": 403, "message": "This request requires user authentication."}}),
        ),
    )
}

async fn limited_handler() -> impl IntoResponse {
    let mut response = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({"error": {"message": "rate limited"}})),
    )
        .into_response();
    response
        .headers_mut()
        .insert("retry-after", "7".parse().unwrap());
    response
}

#[tokio::test]
async fn api_client_maps_search_and_clamps_limit() {
    let state = MockState::default();
    let app = Router::new()
        .route("/v1/search", get(search_handler))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let api = SpotifyApi::with_client(reqwest::Client::new(), format!("http://{addr}/v1"));
    let result = api
        .search(
            "access-token",
            "tide",
            &["track", "album"],
            50,
            0,
            Some("me"),
        )
        .await
        .unwrap();
    assert_eq!(*state.search_limit.lock().unwrap(), Some("10".to_string()));
    assert_eq!(result.query, "tide");
    assert_eq!(result.tracks.len(), 2);
    assert_eq!(result.tracks[0].title, "Tide Line");
    assert_eq!(result.tracks[0].artist_line(), "Aster");
    assert_eq!(result.albums.len(), 1);
    assert_eq!(result.artists.len(), 1);
    assert_eq!(result.artists[0].genres, vec!["dream pop"]);
    assert_eq!(result.next_offset, Some(2));
    server.abort();
}

#[tokio::test]
async fn library_save_falls_back_to_query_parameter() {
    let state = MockState::default();
    let app = Router::new()
        .route("/v1/me/library", put(library_put_handler))
        .route("/v1/me/library/contains", get(library_contains_handler))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let api = SpotifyApi::with_client(reqwest::Client::new(), format!("http://{addr}/v1"));
    let uris = vec![
        "spotify:track:t1".to_string(),
        "spotify:album:al1".to_string(),
    ];
    api.library_save("token", &uris).await.unwrap();
    assert_eq!(state.library_calls.load(Ordering::SeqCst), 2);

    let contains = api.library_contains("token", &uris).await.unwrap();
    assert_eq!(contains.saved, vec![true, false]);
    server.abort();
}

#[tokio::test]
async fn devices_and_player_play_use_expected_methods_and_queries() {
    let state = MockState::default();
    let app = Router::new()
        .route("/v1/me/player/devices", get(devices_handler))
        .route("/v1/me/player/play", put(play_handler))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    let api = SpotifyApi::with_client(reqwest::Client::new(), format!("http://{addr}/v1"));
    let devices = api.devices("access-token").await.unwrap();
    assert_eq!(devices.devices.len(), 2);
    assert_eq!(devices.devices[0].name, "Studio PC");
    assert_eq!(devices.devices[1].id, "phone");

    api.player_play(
        "access-token",
        Some("phone"),
        None,
        Some("spotify:playlist:p1"),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        *state.play_queries.lock().unwrap(),
        vec!["phone".to_string()]
    );
    server.abort();
}

#[tokio::test]
async fn maps_upstream_errors() {
    let app = Router::new()
        .route("/v1/forbidden", get(forbidden_handler))
        .route("/v1/limited", get(limited_handler));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    // Directly exercise the error mapper through the public HTTP helper.
    let http = reqwest::Client::new();
    let api = SpotifyApi::with_client(http, format!("http://{addr}/v1"));
    let err = api.current_user("x").await.unwrap_err();
    assert!(matches!(err, harmonia_spotify::SpotifyError::NotFound));

    let api2 = SpotifyApi::with_client(reqwest::Client::new(), format!("http://{addr}/v1"));
    let err = api2.track("x", "id").await.unwrap_err();
    assert_eq!(err.to_string(), "Spotify resource was not found");
    server.abort();
}

#[test]
fn connect_device_mapper_handles_missing_fields() {
    let device =
        map_connect_device(&json!({"id": "d1", "name": "Kitchen", "volume_percent": 250})).unwrap();
    assert_eq!(device.id, "d1");
    assert_eq!(device.volume_percent, Some(100));
    assert!(map_connect_device(&json!({"name": "No id"})).is_none());
}
