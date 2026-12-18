//! Harmonia backend library: router, state initialisation and server entry.

pub mod auth;
pub mod cache;
pub mod catalog;
pub mod config;
pub mod crypto;
pub mod db;
pub mod error;
pub mod history;
pub mod library;
pub mod pages;
pub mod pairing;
pub mod player;
pub mod ratelimit;
pub mod state;
pub mod sync;
pub mod tokens;
pub mod ws;

use axum::body::Body;
use axum::extract::DefaultBodyLimit;
use axum::http::{header, HeaderValue, Request};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::Json;
use axum::Router;
use config::Config;
use error::AppError;
use harmonia_protocol::ErrorResponse;
use state::AppState;
use std::net::SocketAddr;

/// Maximum accepted HTTP request body (128 KiB).
pub const BODY_LIMIT_BYTES: usize = 128 * 1024;

/// Turn plain-text framework rejections (malformed JSON, wrong Content-Type,
/// oversized bodies) into the documented JSON error envelope. Runs inside the
/// security-headers middleware so rewritten responses still get headers.
async fn json_error_envelope(req: Request<Body>, next: Next) -> Response {
    let response = next.run(req).await;
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    // Keep our own JSON errors and intentional HTML pages untouched; only
    // framework-generated plain-text rejections are normalized.
    let is_handled =
        content_type.starts_with("application/json") || content_type.starts_with("text/html");
    if is_handled || !matches!(status.as_u16(), 400 | 413 | 415 | 422) {
        return response;
    }
    let (code, message) = match status.as_u16() {
        413 => ("bad_request", "Request body is too large."),
        415 => (
            "bad_request",
            "Send JSON with Content-Type: application/json.",
        ),
        422 => (
            "validation_error",
            "Request body is not valid for this endpoint.",
        ),
        _ => ("bad_request", "Request body is not valid JSON."),
    };
    (status, Json(ErrorResponse::new(code, message))).into_response()
}

/// Apply baseline security headers to every response. HTML pages set their own
/// stricter CSP; JSON/API responses get a deny-all CSP.
async fn security_headers(req: Request<Body>, next: Next) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    headers.insert(
        header::STRICT_TRANSPORT_SECURITY,
        HeaderValue::from_static("max-age=31536000; includeSubDomains"),
    );
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        );
    }
    if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// Build the complete Axum router. No CORS layer is installed: native clients
/// call the API directly and browsers have no cross-origin access.
pub fn build_router(state: AppState) -> Router {
    let routes = Router::new()
        .route("/healthz", get(auth::healthz))
        .route("/v1/meta", get(auth::meta))
        .route("/device", get(auth::device_page))
        .route("/v1/auth/device/start", post(auth::device_start))
        .route("/v1/auth/device/poll", post(auth::device_poll))
        .route("/v1/auth/mobile/start", post(auth::mobile_start))
        .route("/v1/auth/mobile/exchange", post(auth::mobile_exchange))
        .route("/v1/auth/spotify/start", get(auth::spotify_start))
        .route("/v1/auth/spotify/callback", get(auth::spotify_callback))
        .route("/v1/device/refresh", post(auth::refresh))
        .route("/v1/me", get(auth::me))
        .route("/v1/logout", post(auth::revoke_current_device))
        .route("/v1/devices/{id}", delete(auth::revoke_device))
        .route("/v1/pairing/sessions", post(pairing::create_session))
        .route(
            "/v1/pairing/sessions/{id}/cancel",
            post(pairing::cancel_session),
        )
        .route("/v1/pairing/claim", post(pairing::claim))
        .route("/v1/catalog/home", get(catalog::home))
        .route("/v1/catalog/search", get(catalog::search))
        .route(
            "/v1/catalog/library",
            get(catalog::library)
                .put(catalog::library_save)
                .delete(catalog::library_remove),
        )
        .route(
            "/v1/catalog/library/contains",
            get(catalog::library_contains),
        )
        .route("/v1/catalog/playlists", post(catalog::create_playlist))
        .route("/v1/catalog/playlists/{id}", get(catalog::playlist_detail))
        .route(
            "/v1/catalog/playlists/{id}/items",
            post(catalog::add_playlist_items)
                .delete(catalog::remove_playlist_items)
                .put(catalog::reorder_playlist_items),
        )
        .route("/v1/catalog/albums/{id}", get(catalog::album))
        .route("/v1/catalog/artists/{id}", get(catalog::artist))
        .route("/v1/catalog/tracks/{id}", get(catalog::track))
        .route("/v1/playback/connect-devices", get(player::connect_devices))
        .route("/v1/playback/handoff", post(player::handoff))
        .route("/v1/player/state", get(player::player_state))
        .route("/v1/player/play", post(player::play))
        .route("/v1/player/pause", post(player::pause))
        .route("/v1/player/next", post(player::next))
        .route("/v1/player/previous", post(player::previous))
        .route("/v1/player/seek", post(player::seek))
        .route("/v1/player/volume", post(player::volume))
        .route("/v1/player/shuffle", post(player::shuffle))
        .route("/v1/player/repeat", post(player::repeat))
        .route("/v1/player/queue", post(player::add_to_queue))
        .route("/v1/history", get(history::list).delete(history::clear))
        .route("/v1/sync/mode", put(sync::set_mode))
        .route("/v1/sync/device", put(sync::set_device))
        .route(
            "/v1/library/tracks",
            get(library::list)
                .post(library::upload)
                .layer(DefaultBodyLimit::max(library::MAX_AUDIO_UPLOAD_BYTES + 64 * 1024)),
        )
        .route(
            "/v1/library/tracks/{id}",
            delete(library::delete),
        )
        .route("/v1/library/tracks/{id}/audio", get(library::audio))
        .route(
            "/v1/library/tracks/{id}/visualizer",
            get(library::visualizer),
        )
        .route("/v1/ws", get(ws::ws_handler))
        .fallback(auth::not_found);

    Router::new()
        .merge(routes)
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .layer(middleware::from_fn(json_error_envelope))
        .layer(middleware::from_fn(security_headers))
        .with_state(state)
}

/// Delete expired one-time auth rows older than one day so the database does
/// not grow without limit. Returns the number of deleted rows.
pub async fn cleanup_expired_auth_rows(db: &sqlx::SqlitePool, now_ms: i64) -> Result<u64, sqlx::Error> {
    let cutoff = now_ms - 24 * 60 * 60 * 1000;
    let mut deleted = 0;
    for statement in [
        "DELETE FROM oauth_states WHERE expires_at < ?",
        "DELETE FROM device_codes WHERE expires_at < ?",
        "DELETE FROM pairing_sessions WHERE expires_at < ?",
        "DELETE FROM mobile_exchange_codes WHERE expires_at < ?",
    ] {
        deleted += sqlx::query(statement)
            .bind(cutoff)
            .execute(db)
            .await?
            .rows_affected();
    }
    Ok(deleted)
}

/// Open the database, run migrations and build shared state.
pub async fn init_state(config: Config) -> anyhow::Result<AppState> {
    let db = db::connect(&config.database_url).await?;
    db::run_migrations(&db).await?;
    let _ = cleanup_expired_auth_rows(&db, db::now_ms()).await;
    let state = AppState::new(config, db)?;
    Ok(state)
}

/// Serve until Ctrl-C / SIGTERM.
pub async fn serve(config: Config) -> anyhow::Result<()> {
    let bind_addr = config.bind_addr.clone();
    let state = init_state(config).await?;
    let cleanup_db = state.db().clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            ticker.tick().await;
            if let Err(err) = cleanup_expired_auth_rows(&cleanup_db, db::now_ms()).await {
                tracing::warn!(error = %err, "expired auth row cleanup failed");
            }
        }
    });
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&bind_addr)
        .await
        .map_err(|e| anyhow::anyhow!("could not bind {bind_addr}: {e}"))?;
    let local = listener.local_addr()?;
    tracing::info!(%local, "Harmonia backend listening");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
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
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("shutdown signal received");
}

/// Used by tests to check that every AppError serializes as the documented
/// error envelope.
#[allow(dead_code)]
pub fn error_envelope(err: &AppError) -> harmonia_protocol::ErrorResponse {
    harmonia_protocol::ErrorResponse::new(&err.code, &err.message)
}
