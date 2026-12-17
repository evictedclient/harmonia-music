//! QR pairing: desktop creates a single-use, short-lived pairing session;
//! the phone scans the QR and claims it for a device token pair.

use crate::crypto::hash_secret;
use crate::db::{new_id, now_ms, random_secret};
use crate::error::AppError;
use crate::ratelimit::{enforce, ClientPeer};
use crate::state::AppState;
use crate::ws::broadcast_devices_changed;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use harmonia_protocol::error_codes::{self, PAIRING_EXPIRED, PAIRING_USED};
use harmonia_protocol::{
    PairingClaimRequest, PairingPayload, PairingSession, PairingSessionRequest, TokenPair,
    PAIRING_TTL_SECS,
};
use qrcode::render::svg;
use qrcode::QrCode;
use sqlx::Row;

/// `POST /v1/pairing/sessions` (authenticated desktop).
pub async fn create_session(
    State(state): State<AppState>,
    auth: crate::auth::AuthDevice,
    body: Option<Json<PairingSessionRequest>>,
) -> Result<(StatusCode, Json<PairingSession>), AppError> {
    let _ = body; // optional label; the session is always bound to the caller
    let now = now_ms();
    let token = random_secret();
    let payload = PairingPayload::new(&state.config().public_url, &token)
        .map_err(|e| AppError::internal(format!("pairing payload: {e}")))?;
    let uri = payload.to_uri();

    let code =
        QrCode::new(uri.as_bytes()).map_err(|e| AppError::internal(format!("qr encode: {e}")))?;
    let qr_svg = code
        .render::<svg::Color>()
        .min_dimensions(300, 300)
        .quiet_zone(true)
        .dark_color(svg::Color("#06141B"))
        .light_color(svg::Color("#F4EDDF"))
        .build();

    let expires_at = now + PAIRING_TTL_SECS * 1000;
    let id = new_id();
    sqlx::query(
        "INSERT INTO pairing_sessions (id, account_id, created_by_device_id, secret_hash, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth.account_id)
    .bind(&auth.device_id)
    .bind(hash_secret(&token))
    .bind(now)
    .bind(expires_at)
    .execute(state.db())
    .await?;

    // Never log payload, token or QR contents.
    Ok((
        StatusCode::CREATED,
        Json(PairingSession {
            id,
            payload: uri,
            qr_svg,
            expires_at,
            expires_in_secs: PAIRING_TTL_SECS as u32,
        }),
    ))
}

/// `POST /v1/pairing/claim` (unauthenticated; the 256-bit secret is the proof).
pub async fn claim(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Json(req): Json<PairingClaimRequest>,
) -> Result<Json<TokenPair>, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "pairing_claim",
        30,
        300,
    )?;
    let token = req.token.trim();
    if !(32..=128).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(AppError::new(
            StatusCode::NOT_FOUND,
            error_codes::NOT_FOUND,
            "Pairing code was not recognized.",
        ));
    }
    let device_name = req.device_name.trim();
    if device_name.is_empty()
        || device_name.chars().count() > 64
        || device_name.chars().any(|c| c.is_control())
    {
        return Err(AppError::validation(
            "Device name must be between 1 and 64 characters.",
        ));
    }

    let now = now_ms();
    let hash = hash_secret(token);
    let mut tx = state.db().begin().await?;
    let row = sqlx::query(
        "SELECT id, account_id, expires_at, claimed_at, cancelled_at FROM pairing_sessions WHERE secret_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        AppError::new(
            StatusCode::NOT_FOUND,
            error_codes::NOT_FOUND,
            "Pairing code was not recognized.",
        )
    })?;
    let id: String = row.get("id");
    let account_id: String = row.get("account_id");
    let expires_at: i64 = row.get("expires_at");
    let claimed_at: Option<i64> = row.get("claimed_at");
    let cancelled_at: Option<i64> = row.get("cancelled_at");
    if claimed_at.is_some() {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            PAIRING_USED,
            "This pairing code was already used. Show a new code on the desktop.",
        ));
    }
    if cancelled_at.is_some() || expires_at <= now {
        return Err(AppError::new(
            StatusCode::GONE,
            PAIRING_EXPIRED,
            "This pairing code has expired. Show a new code on the desktop.",
        ));
    }

    let device_id = new_id();
    let claimed = sqlx::query(
        "UPDATE pairing_sessions SET claimed_at = ?, claimed_by_device_id = ? WHERE id = ? AND claimed_at IS NULL AND cancelled_at IS NULL AND expires_at > ?",
    )
    .bind(now)
    .bind(&device_id)
    .bind(&id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if claimed.rows_affected() != 1 {
        return Err(AppError::new(
            StatusCode::CONFLICT,
            PAIRING_USED,
            "This pairing code is no longer available. Show a new code on the desktop.",
        ));
    }

    // Create the device and issue tokens inside the same transaction.
    sqlx::query(
        "INSERT INTO devices (id, account_id, name, platform, created_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&device_id)
    .bind(&account_id)
    .bind(device_name)
    .bind(req.platform.as_str())
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let pair = crate::db::issue_tokens_for_device(&mut tx, &device_id, now).await?;
    tx.commit().await?;

    // Broadcast the newly linked device and fresh device list to the account.
    broadcast_devices_changed(&state, &account_id, Some(pair.device.clone())).await;
    Ok(Json(pair))
}

/// `POST /v1/pairing/sessions/{id}/cancel` (authenticated desktop).
pub async fn cancel_session(
    State(state): State<AppState>,
    auth: crate::auth::AuthDevice,
    Path(session_id): Path<String>,
) -> Result<StatusCode, AppError> {
    if session_id.is_empty() || session_id.len() > 64 {
        return Err(AppError::not_found("Pairing session was not found."));
    }
    let now = now_ms();
    let result = sqlx::query(
        "UPDATE pairing_sessions SET cancelled_at = ? WHERE id = ? AND account_id = ? AND claimed_at IS NULL",
    )
    .bind(now)
    .bind(&session_id)
    .bind(&auth.account_id)
    .execute(state.db())
    .await?;
    let exists = sqlx::query("SELECT 1 FROM pairing_sessions WHERE id = ? AND account_id = ?")
        .bind(&session_id)
        .bind(&auth.account_id)
        .fetch_optional(state.db())
        .await?;
    if exists.is_none() {
        return Err(AppError::not_found("Pairing session was not found."));
    }
    let _ = result; // idempotent while unclaimed
    Ok(StatusCode::NO_CONTENT)
}
