//! Spotify Connect proxy: device list, handoff and playback controls.
//!
//! These endpoints let the iPhone play independently through the official
//! Spotify app and let users hand the session between Soloist and a phone.

use crate::auth::AuthDevice;
use crate::error::AppError;
use crate::state::AppState;
use crate::tokens::with_spotify_token;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use harmonia_protocol::error_codes;
use harmonia_protocol::{
    ConnectDevicesResponse, DeviceScopedRequest, HandoffRequest, PlayRequest, PlaybackStatus,
    QueueAddRequest, RepeatMode, RepeatRequest, SeekRequest, ShuffleRequest, SpotifyPlayerState,
    VolumeRequest,
};

fn clean_device_id(device_id: Option<&str>) -> Result<Option<String>, AppError> {
    match device_id.map(str::trim).filter(|id| !id.is_empty()) {
        None => Ok(None),
        Some(id) => {
            if id.len() > 256 || id.chars().any(|c| c.is_control()) {
                return Err(AppError::validation("Invalid Spotify device id."));
            }
            Ok(Some(id.to_string()))
        }
    }
}

fn validate_playback_uri(uri: &str, label: &str) -> Result<(), AppError> {
    let trimmed = uri.trim();
    if trimmed.len() > 300
        || !trimmed.starts_with("spotify:")
        || trimmed.len() < 12
        || trimmed
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
    {
        return Err(AppError::validation(format!("Invalid {label}.")));
    }
    Ok(())
}

fn player_error(err: AppError) -> AppError {
    if err.status == StatusCode::NOT_FOUND {
        AppError::new(
            StatusCode::NOT_FOUND,
            error_codes::SPOTIFY_DEVICE_NOT_FOUND,
            "No active Spotify device was found. Open Spotify on your phone or PC, then try again.",
        )
    } else if err.status == StatusCode::FORBIDDEN
        && err.code != error_codes::SPOTIFY_PREMIUM_REQUIRED
    {
        AppError::new(
            StatusCode::FORBIDDEN,
            error_codes::SPOTIFY_PREMIUM_REQUIRED,
            "Spotify Premium is required for playback control.",
        )
    } else {
        err
    }
}

pub async fn connect_devices(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<Json<ConnectDevicesResponse>, AppError> {
    let integration = state.spotify()?;
    let api = &integration.api;
    let devices = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.devices(&token).await
    })
    .await
    .map_err(player_error)?;
    Ok(Json(devices))
}

pub async fn handoff(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<HandoffRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = clean_device_id(Some(&req.device_id))?
        .ok_or_else(|| AppError::validation("Choose a Spotify Connect device."))?;
    let play = req.play.unwrap_or(true);
    let api = &integration.api;
    let device_ref = device_id.as_str();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.transfer_playback(&token, device_ref, play).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn player_state(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<Json<SpotifyPlayerState>, AppError> {
    let integration = state.spotify()?;
    let api = &integration.api;
    let state_opt = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_state(&token).await
    })
    .await
    .map_err(player_error)?;
    let result = state_opt.unwrap_or_else(|| SpotifyPlayerState {
        device: None,
        status: PlaybackStatus::Idle,
        track: None,
        context_uri: None,
        position_ms: 0,
        timestamp_ms: crate::db::now_ms(),
        shuffle: false,
        repeat: RepeatMode::Off,
        volume_percent: None,
    });
    Ok(Json(result))
}

pub async fn play(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<PlayRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = clean_device_id(req.device_id.as_deref())?;
    if req.uris.is_some() && req.context_uri.is_some() {
        return Err(AppError::validation(
            "Provide either uris or context_uri, not both.",
        ));
    }
    if let Some(uris) = &req.uris {
        if uris.is_empty() || uris.len() > 100 {
            return Err(AppError::validation(
                "Provide between 1 and 100 track URIs.",
            ));
        }
        for uri in uris {
            validate_playback_uri(uri, "track URI")?;
        }
    }
    if let Some(context) = &req.context_uri {
        validate_playback_uri(context, "context URI")?;
    }
    if let Some(offset) = &req.offset_uri {
        validate_playback_uri(offset, "offset URI")?;
    }
    let api = &integration.api;
    let uris = req.uris.as_deref();
    let context = req.context_uri.as_deref();
    let offset = req.offset_uri.as_deref();
    let position = req.position_ms;
    let device_ref = device_id.as_deref();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_play(&token, device_ref, uris, context, offset, position)
            .await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

fn scoped_device(body: Option<Json<DeviceScopedRequest>>) -> Result<Option<String>, AppError> {
    let device_id = body.and_then(|Json(req)| req.device_id);
    clean_device_id(device_id.as_deref())
}

pub async fn pause(
    State(state): State<AppState>,
    auth: AuthDevice,
    body: Option<Json<DeviceScopedRequest>>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = scoped_device(body)?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_pause(&token, device_ref).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn next(
    State(state): State<AppState>,
    auth: AuthDevice,
    body: Option<Json<DeviceScopedRequest>>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = scoped_device(body)?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_next(&token, device_ref).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn previous(
    State(state): State<AppState>,
    auth: AuthDevice,
    body: Option<Json<DeviceScopedRequest>>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = scoped_device(body)?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_previous(&token, device_ref).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn seek(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<SeekRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = clean_device_id(req.device_id.as_deref())?;
    if req.position_ms > 86_400_000 {
        return Err(AppError::validation("Seek position is out of range."));
    }
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    let position = req.position_ms;
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_seek(&token, device_ref, position).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn volume(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<VolumeRequest>,
) -> Result<StatusCode, AppError> {
    if req.volume > 100 {
        return Err(AppError::validation("Volume must be between 0 and 100."));
    }
    let integration = state.spotify()?;
    let device_id = clean_device_id(req.device_id.as_deref())?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    let volume = req.volume;
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_volume(&token, device_ref, volume).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn shuffle(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<ShuffleRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = clean_device_id(req.device_id.as_deref())?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    let enabled = req.enabled;
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_shuffle(&token, device_ref, enabled).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn repeat(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<RepeatRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    let device_id = clean_device_id(req.device_id.as_deref())?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    let mode = req.mode;
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_repeat(&token, device_ref, mode).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn add_to_queue(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<QueueAddRequest>,
) -> Result<StatusCode, AppError> {
    validate_playback_uri(&req.uri, "queue URI")?;
    let integration = state.spotify()?;
    let device_id = clean_device_id(req.device_id.as_deref())?;
    let api = &integration.api;
    let device_ref = device_id.as_deref();
    let uri = req.uri.trim();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.player_add_to_queue(&token, device_ref, uri).await
    })
    .await
    .map_err(player_error)?;
    Ok(StatusCode::NO_CONTENT)
}
