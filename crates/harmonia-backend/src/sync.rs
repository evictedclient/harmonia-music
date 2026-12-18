//! Sync mode (shared vs independent playback) and playback-device selection.

use crate::auth::AuthDevice;
use crate::error::AppError;
use crate::state::AppState;
use crate::ws;
use axum::extract::State;
use axum::Json;
use harmonia_protocol::{SyncDeviceRequest, SyncModeRequest, SyncSettings};

/// `PUT /v1/sync/mode` — turn device sync on or off for this account.
pub async fn set_mode(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(request): Json<SyncModeRequest>,
) -> Result<Json<SyncSettings>, AppError> {
    let settings = ws::set_sync_mode(&state, &auth.account_id, request.enabled).await?;
    Ok(Json(settings))
}

/// `PUT /v1/sync/device` — choose which signed-in device plays the shared
/// session while synced (this PC or the iPhone).
pub async fn set_device(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(request): Json<SyncDeviceRequest>,
) -> Result<Json<SyncSettings>, AppError> {
    let device_id = request.device_id.trim();
    if device_id.is_empty() || device_id.len() > 64 {
        return Err(AppError::validation("Choose a device to play from."));
    }
    let settings = ws::set_sync_device(&state, &auth.account_id, device_id).await?;
    Ok(Json(settings))
}
