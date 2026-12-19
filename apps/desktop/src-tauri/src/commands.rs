//! Tauri commands exposed to the Harmonia UI. Argument names use snake_case to
//! match `apps/desktop/src/tauri-bridge.ts` and `docs/DESKTOP_BRIDGE.md`.

use crate::state::*;
use crate::{audio, backend, config, error::BridgeError, soloist};
use harmonia_protocol::*;
use reqwest::Method;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{AppHandle, State};

type Host<'a> = State<'a, Arc<HostState>>;

fn host(state: &Host<'_>) -> Arc<HostState> {
    state.inner().clone()
}

// ---------------------------------------------------------------------------
// Validation helpers
// ---------------------------------------------------------------------------

fn validate_token_id(value: &str, label: &str) -> Result<String, BridgeError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(BridgeError::validation(format!(
            "That {label} is not valid."
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_spotify_uri(value: &str, kinds: &[&str], label: &str) -> Result<String, BridgeError> {
    let trimmed = value.trim();
    let valid_shape =
        trimmed.len() >= 10 && trimmed.len() <= 250 && trimmed.starts_with("spotify:");
    let parts: Vec<&str> = trimmed.split(':').collect();
    let valid_parts = parts.len() >= 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && part.len() <= 80
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    if !valid_shape || !valid_parts || parts.first() != Some(&"spotify") {
        return Err(BridgeError::validation(format!(
            "That {label} is not a valid Spotify link."
        )));
    }
    if !kinds.is_empty() && !kinds.contains(&parts[1]) {
        return Err(BridgeError::validation(format!(
            "That {label} type is not supported here."
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_player_command(command: &PlayerCommand) -> Result<(), BridgeError> {
    match command {
        PlayerCommand::Play { uri: Some(uri) } => {
            validate_spotify_uri(
                uri,
                &["track", "album", "playlist", "artist", "episode", "show"],
                "playback link",
            )?;
        }
        PlayerCommand::Play { uri: None }
        | PlayerCommand::Pause
        | PlayerCommand::Next
        | PlayerCommand::Previous
        | PlayerCommand::Activate
        | PlayerCommand::Deactivate => {}
        PlayerCommand::Seek { position_ms } => {
            if *position_ms > 86_400_000 {
                return Err(BridgeError::validation(
                    "That seek position is out of range.",
                ));
            }
        }
        PlayerCommand::SetVolume { volume } => {
            if *volume > 100 {
                return Err(BridgeError::validation("Volume must be between 0 and 100."));
            }
        }
        PlayerCommand::SetShuffle { .. } | PlayerCommand::SetRepeat { .. } => {}
        PlayerCommand::AddToQueue { uri } => {
            validate_spotify_uri(uri, &["track"], "track")?;
        }
    }
    Ok(())
}

fn validate_text(value: &str, label: &str, min: usize, max: usize) -> Result<String, BridgeError> {
    let trimmed = value.trim();
    let count = trimmed.chars().count();
    if count < min || count > max {
        return Err(BridgeError::validation(format!(
            "{label} must be between {min} and {max} characters."
        )));
    }
    if trimmed.chars().any(|c| c.is_control() && c != '\n') {
        return Err(BridgeError::validation(format!(
            "{label} contains invalid characters."
        )));
    }
    Ok(trimmed.to_string())
}

// ---------------------------------------------------------------------------
// Bootstrap, sign-in and devices
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn app_bootstrap(state: Host<'_>) -> Result<Bootstrap, BridgeError> {
    Ok(state.bootstrap().await)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_backend_url(
    app: AppHandle,
    state: Host<'_>,
    backend_url: String,
) -> Result<AuthState, BridgeError> {
    let state = host(&state);
    let normalized = config::normalize_backend_url(&backend_url)?;
    let old_url = state.backend_url();
    let signed_in = state
        .auth
        .lock()
        .expect("auth lock poisoned")
        .token
        .is_some();
    {
        let mut local = state.config.lock().expect("config lock poisoned");
        local.backend_url = Some(normalized.clone());
    }
    state.save_config()?;
    if signed_in && old_url != normalized {
        backend::clear_auth(&state, &app, None);
    }
    Ok(state.auth_state())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn auth_start_device_flow(
    app: AppHandle,
    state: Host<'_>,
) -> Result<DeviceAuthStart, BridgeError> {
    let state = host(&state);
    backend::start_device_flow(&state, &app).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn auth_cancel(app: AppHandle, state: Host<'_>) -> Result<AuthState, BridgeError> {
    let state = host(&state);
    {
        let mut auth = state.auth.lock().expect("auth lock poisoned");
        auth.flow_generation = auth.flow_generation.wrapping_add(1);
        auth.flow = None;
        auth.connecting = false;
        auth.error = None;
    }
    state.emit_auth(&app);
    Ok(state.auth_state())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn auth_logout(app: AppHandle, state: Host<'_>) -> Result<AuthState, BridgeError> {
    let state = host(&state);
    // Pause Soloist before revoking the session so playback stops with sign-out.
    let _ = state
        .execute_local_command(&harmonia_protocol::PlayerCommand::Pause)
        .await;
    let token = state.auth.lock().expect("auth lock poisoned").token.clone();
    if let Some(pair) = token {
        let url = format!("{}/v1/logout", state.backend_url());
        let _ = state
            .http
            .post(&url)
            .bearer_auth(&pair.access_token)
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await;
    }
    backend::clear_auth(&state, &app, None);
    Ok(state.auth_state())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pairing_create(
    app: AppHandle,
    state: Host<'_>,
) -> Result<PairingSession, BridgeError> {
    let state = host(&state);
    let body = json!({ "device_name": state.local_device_name() });
    backend::api_json::<PairingSession>(
        &state,
        &app,
        Method::POST,
        "/v1/pairing/sessions",
        &[],
        Some(body),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pairing_cancel(
    app: AppHandle,
    state: Host<'_>,
    session_id: String,
) -> Result<(), BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&session_id, "pairing session")?;
    backend::api_empty(
        &state,
        &app,
        Method::POST,
        &format!("/v1/pairing/sessions/{id}/cancel"),
        &[],
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn device_unlink(
    app: AppHandle,
    state: Host<'_>,
    device_id: String,
) -> Result<(), BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&device_id, "device")?;
    if state.local_device_id().as_deref() != Some(id.as_str()) {
        return Err(BridgeError::new(
            "forbidden",
            "Each device signs in separately. Sign out on that device instead.",
        ));
    }
    let _ = state
        .execute_local_command(&harmonia_protocol::PlayerCommand::Pause)
        .await;
    backend::api_empty(
        &state,
        &app,
        Method::DELETE,
        &format!("/v1/devices/{id}"),
        &[],
        None,
    )
    .await?;
    backend::clear_auth(&state, &app, None);
    Ok(())
}

// ---------------------------------------------------------------------------
// Soloist
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn soloist_get_status(state: Host<'_>) -> Result<SoloistStatus, BridgeError> {
    Ok(state.soloist.lock().await.status.clone())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn soloist_configure(
    app: AppHandle,
    state: Host<'_>,
    binary_path: Option<String>,
    api_key: Option<String>,
    device_name: Option<String>,
    auto_launch: Option<bool>,
) -> Result<SoloistStatus, BridgeError> {
    let state = host(&state);
    soloist::configure(&state, &app, binary_path, api_key, device_name, auto_launch).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pick_soloist_binary() -> Result<Option<String>, BridgeError> {
    let picked = rfd::AsyncFileDialog::new()
        .set_title("Choose the Spotify Soloist executable")
        .add_filter("Soloist executable", &["exe"])
        .pick_file()
        .await;
    Ok(picked.map(|file| file.path().display().to_string()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn soloist_start(app: AppHandle, state: Host<'_>) -> Result<SoloistStatus, BridgeError> {
    let state = host(&state);
    soloist::start(&state, &app).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn soloist_stop(app: AppHandle, state: Host<'_>) -> Result<SoloistStatus, BridgeError> {
    let state = host(&state);
    soloist::stop(&state, &app).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn open_external(url: String) -> Result<(), BridgeError> {
    let safe = config::normalize_open_url(&url)?;
    open::that(safe)
        .map_err(|e| BridgeError::new("open_failed", format!("Could not open the link: {e}")))
}

// ---------------------------------------------------------------------------
// Playback routing
// ---------------------------------------------------------------------------

/// Route a validated player command to an explicit target, the current remote
/// playback owner, or local Soloist. Shared by the `player_command` Tauri
/// command and the tray's Play / Pause item.
pub async fn dispatch_player_command(
    state: &Arc<HostState>,
    command: PlayerCommand,
    target_device_id: Option<String>,
) -> Result<CommandOutcome, BridgeError> {
    validate_player_command(&command)?;
    let local_id = state.local_device_id();

    let explicit_target = match target_device_id {
        Some(raw) if !raw.trim().is_empty() => Some(validate_token_id(&raw, "device target")?),
        _ => None,
    };

    let sync_enabled = state.sync_enabled();
    let remote_target: Option<Option<String>> = if let Some(target) = explicit_target {
        if local_id.as_deref() == Some(target.as_str()) {
            None
        } else if !sync_enabled {
            return Err(BridgeError::new(
                "sync_disabled",
                "Devices are unsynced. Sync them to control music on another device.",
            ));
        } else {
            Some(Some(target))
        }
    } else if !sync_enabled {
        // Unsynced: this PC plays on its own and ignores the shared session.
        None
    } else {
        // Prefer the account's chosen playback device so a transport command
        // never starts Soloist on this PC while the iPhone is chosen, even
        // when the shared snapshot is still empty.
        let sync = state.sync_settings();
        if let Some(chosen) = sync.playback_device_id.as_deref() {
            if local_id.as_deref() != Some(chosen) {
                Some(Some(chosen.to_string()))
            } else {
                None
            }
        } else {
            let owner = state
                .playback
                .lock()
                .expect("playback lock poisoned")
                .as_ref()
                .map(|snapshot| snapshot.owner_device_id.clone())
                .unwrap_or_default();
            if !owner.is_empty() && local_id.as_deref() != Some(owner.as_str()) {
                Some(None)
            } else {
                None
            }
        }
    };

    if let Some(target) = remote_target {
        let command_id = uuid::Uuid::new_v4().to_string();
        let sent = state.send_ws(ClientMessage::RemoteCommand {
            target_device_id: target,
            command_id: command_id.clone(),
            command,
        });
        if !sent {
            return Err(BridgeError::new(
                "not_connected",
                "Connect to your Harmonia backend to control another device.",
            ));
        }
        return Ok(CommandOutcome {
            command_id: Some(command_id),
            routed_to: "remote".into(),
        });
    }

    // Unsynced PC playback after the phone made Soloist step aside: restart
    // Soloist (Harmonia only) and make this PC the chosen device again.
    let suspended = state
        .soloist_suspended
        .swap(false, std::sync::atomic::Ordering::Relaxed);
    if suspended {
        let needs_start = {
            let soloist = state.soloist.lock().await;
            !matches!(
                soloist.status.state,
                crate::state::SoloistState::Running | crate::state::SoloistState::Starting
            )
        };
        if needs_start {
            if let Err(err) = soloist::start(state, &state.app_handle).await {
                tracing::warn!(error = %err, "could not restart Soloist for local playback");
            }
            if let Some(local_id) = local_id.clone() {
                if state.sync_settings().playback_device_id.as_deref() != Some(local_id.as_str()) {
                    match backend::api_json::<harmonia_protocol::SyncSettings>(
                        state,
                        &state.app_handle,
                        Method::PUT,
                        "/v1/sync/device",
                        &[],
                        Some(json!({ "device_id": local_id })),
                    )
                    .await
                    {
                        Ok(settings) => {
                            backend::apply_sync_settings(&state.app_handle, state, settings).await
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "could not reclaim local playback device")
                        }
                    }
                }
            }
        }
    }

    state.execute_local_command(&command).await?;
    Ok(CommandOutcome {
        command_id: None,
        routed_to: "local".into(),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn player_command(
    state: Host<'_>,
    command: PlayerCommand,
    target_device_id: Option<String>,
) -> Result<CommandOutcome, BridgeError> {
    dispatch_player_command(&host(&state), command, target_device_id).await
}

// ---------------------------------------------------------------------------
// Sync mode and chosen playback device
// ---------------------------------------------------------------------------

/// The Spotify URI Soloist is on right now, if any. With `playing_only`, a
/// paused or idle track is not returned.
pub(crate) fn local_spotify_track(
    state: &Arc<HostState>,
    playing_only: bool,
) -> Option<String> {
    let snapshot = state
        .local_playback
        .lock()
        .expect("local playback lock poisoned")
        .clone()?;
    let idle = snapshot.status == harmonia_protocol::PlaybackStatus::Idle;
    if idle || (playing_only && snapshot.status != harmonia_protocol::PlaybackStatus::Playing) {
        return None;
    }
    snapshot
        .track
        .map(|track| track.uri)
        .filter(|uri| uri.starts_with("spotify:"))
}

/// Ask another signed-in device to start the Spotify song this PC was playing,
/// so the song continues when the playback device changes. Both the Tauri
/// command and the `SyncState` broadcast can report the same switch, so a
/// repeat for the same device and track within a few seconds is skipped.
pub(crate) fn handoff_spotify_to_device(
    state: &Arc<HostState>,
    device_id: &str,
    uri: Option<String>,
) {
    let Some(uri) = uri else { return };
    if state.local_device_id().as_deref() == Some(device_id) {
        return;
    }
    let now = crate::state::now_ms();
    let mut last = state.last_handoff.lock().expect("handoff lock poisoned");
    if let Some((prev_device, prev_uri, prev_at)) = last.as_ref() {
        if prev_device == device_id && prev_uri == &uri && now.saturating_sub(*prev_at) < 8_000 {
            return;
        }
    }
    let sent = state.send_ws(ClientMessage::RemoteCommand {
        target_device_id: Some(device_id.to_string()),
        command_id: uuid::Uuid::new_v4().to_string(),
        command: PlayerCommand::Play { uri: Some(uri.clone()) },
    });
    // Only remember a handoff that was actually sent, so a dropped frame can be
    // retried on the next switch.
    if sent {
        *last = Some((device_id.to_string(), uri, now));
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_set_enabled(
    app: AppHandle,
    state: Host<'_>,
    enabled: bool,
) -> Result<harmonia_protocol::SyncSettings, BridgeError> {
    let state = host(&state);
    let handoff_uri = if enabled && !state.sync_enabled() && state.local_playback_visible() {
        local_spotify_track(&state, false)
    } else {
        None
    };
    let settings: harmonia_protocol::SyncSettings = backend::api_json(
        &state,
        &app,
        Method::PUT,
        "/v1/sync/mode",
        &[],
        Some(json!({ "enabled": enabled })),
    )
    .await?;
    backend::apply_sync_settings(&app, &state, settings.clone()).await;
    if settings.sync_enabled {
        if let Some(chosen) = settings.playback_device_id.as_deref() {
            handoff_spotify_to_device(&state, chosen, handoff_uri);
        }
    }
    Ok(settings)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn sync_set_device(
    app: AppHandle,
    state: Host<'_>,
    device_id: String,
) -> Result<harmonia_protocol::SyncSettings, BridgeError> {
    let state = host(&state);
    let device_id = validate_token_id(&device_id, "playback device")?;
    let handoff_uri = if state.local_playback_visible() {
        local_spotify_track(&state, false)
    } else {
        None
    };
    let settings: harmonia_protocol::SyncSettings = backend::api_json(
        &state,
        &app,
        Method::PUT,
        "/v1/sync/device",
        &[],
        Some(json!({ "device_id": device_id })),
    )
    .await?;
    backend::apply_sync_settings(&app, &state, settings.clone()).await;
    if settings.sync_enabled {
        handoff_spotify_to_device(&state, &device_id, handoff_uri);
    }
    Ok(settings)
}

// ---------------------------------------------------------------------------
// Catalogue and library
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_home(app: AppHandle, state: Host<'_>) -> Result<HomeFeed, BridgeError> {
    let state = host(&state);
    backend::api_json::<HomeFeed>(&state, &app, Method::GET, "/v1/catalog/home", &[], None).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_search(
    app: AppHandle,
    state: Host<'_>,
    query: String,
    types: Option<Vec<String>>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<SearchResults, BridgeError> {
    let state = host(&state);
    let query = validate_text(&query, "Search text", 1, 200)?;
    let allowed = ["track", "album", "artist", "playlist"];
    let requested = types.unwrap_or_default();
    let mut clean_types: Vec<&str> = Vec::new();
    for kind in requested {
        let lower = kind.trim().to_ascii_lowercase();
        if let Some(found) = allowed.iter().find(|candidate| **candidate == lower) {
            if !clean_types.contains(found) {
                clean_types.push(found);
            }
        }
    }
    if clean_types.is_empty() {
        clean_types.extend(allowed.iter().copied());
    }
    let limit = limit.unwrap_or(5).clamp(1, MAX_SEARCH_LIMIT as i64);
    let offset = offset.unwrap_or(0).clamp(0, 10_000);
    let query_params = vec![
        ("q", query),
        ("type", clean_types.join(",")),
        ("limit", limit.to_string()),
        ("offset", offset.to_string()),
    ];
    backend::api_json::<SearchResults>(
        &state,
        &app,
        Method::GET,
        "/v1/catalog/search",
        &query_params,
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_library(
    app: AppHandle,
    state: Host<'_>,
) -> Result<LibrarySnapshot, BridgeError> {
    let state = host(&state);
    backend::api_json::<LibrarySnapshot>(
        &state,
        &app,
        Method::GET,
        "/v1/catalog/library",
        &[],
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_playlist(
    app: AppHandle,
    state: Host<'_>,
    playlist_id: String,
    offset: Option<i64>,
) -> Result<PlaylistDetail, BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&playlist_id, "playlist ID")?;
    let offset = offset.unwrap_or(0).clamp(0, 1_000_000);
    let query = vec![("offset", offset.to_string())];
    backend::api_json::<PlaylistDetail>(
        &state,
        &app,
        Method::GET,
        &format!("/v1/catalog/playlists/{id}"),
        &query,
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_album(
    app: AppHandle,
    state: Host<'_>,
    album_id: String,
) -> Result<AlbumDetail, BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&album_id, "album ID")?;
    backend::api_json::<AlbumDetail>(
        &state,
        &app,
        Method::GET,
        &format!("/v1/catalog/albums/{id}"),
        &[],
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn catalog_artist(
    app: AppHandle,
    state: Host<'_>,
    artist_id: String,
) -> Result<ArtistDetail, BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&artist_id, "artist ID")?;
    backend::api_json::<ArtistDetail>(
        &state,
        &app,
        Method::GET,
        &format!("/v1/catalog/artists/{id}"),
        &[],
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn library_contains(
    app: AppHandle,
    state: Host<'_>,
    uris: Vec<String>,
) -> Result<SavedItemsResponse, BridgeError> {
    let state = host(&state);
    if uris.is_empty() {
        return Ok(SavedItemsResponse { saved: Vec::new() });
    }
    if uris.len() > 2_000 {
        return Err(BridgeError::validation("Too many items to check at once."));
    }
    let mut clean = Vec::with_capacity(uris.len());
    for uri in &uris {
        clean.push(validate_spotify_uri(
            uri,
            &[
                "track",
                "album",
                "artist",
                "playlist",
                "show",
                "episode",
                "audiobook",
            ],
            "library item",
        )?);
    }
    let mut saved = Vec::with_capacity(clean.len());
    for chunk in clean.chunks(40) {
        let query = vec![("uris", chunk.join(","))];
        let page: SavedItemsResponse = backend::api_json(
            &state,
            &app,
            Method::GET,
            "/v1/catalog/library/contains",
            &query,
            None,
        )
        .await?;
        saved.extend(page.saved);
    }
    saved.truncate(clean.len());
    Ok(SavedItemsResponse { saved })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn library_set_saved(
    app: AppHandle,
    state: Host<'_>,
    uri: String,
    saved: bool,
) -> Result<(), BridgeError> {
    let state = host(&state);
    let uri = validate_spotify_uri(
        &uri,
        &[
            "track",
            "album",
            "artist",
            "playlist",
            "show",
            "episode",
            "audiobook",
        ],
        "library item",
    )?;
    let method = if saved { Method::PUT } else { Method::DELETE };
    backend::api_empty(
        &state,
        &app,
        method,
        "/v1/catalog/library",
        &[],
        Some(json!({ "uris": [uri] })),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn playlist_create(
    app: AppHandle,
    state: Host<'_>,
    name: String,
    description: Option<String>,
    public: Option<bool>,
) -> Result<PlaylistSummary, BridgeError> {
    let state = host(&state);
    let name = validate_text(&name, "Playlist name", 1, 100)?;
    let description = match description {
        Some(text) if !text.trim().is_empty() => Some(validate_text(&text, "Description", 1, 300)?),
        _ => None,
    };
    let mut body = serde_json::Map::new();
    body.insert("name".into(), Value::String(name));
    if let Some(description) = description {
        body.insert("description".into(), Value::String(description));
    }
    if let Some(public) = public {
        body.insert("public".into(), Value::Bool(public));
    }
    backend::api_json::<PlaylistSummary>(
        &state,
        &app,
        Method::POST,
        "/v1/catalog/playlists",
        &[],
        Some(Value::Object(body)),
    )
    .await
}

fn validate_playlist_uris(uris: &[String]) -> Result<Vec<String>, BridgeError> {
    if uris.is_empty() || uris.len() > 100 {
        return Err(BridgeError::validation(
            "Choose between 1 and 100 tracks for one playlist change.",
        ));
    }
    let mut clean = Vec::with_capacity(uris.len());
    for uri in uris {
        clean.push(validate_spotify_uri(uri, &["track", "episode"], "track")?);
    }
    Ok(clean)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn playlist_add_items(
    app: AppHandle,
    state: Host<'_>,
    playlist_id: String,
    uris: Vec<String>,
    position: Option<i64>,
) -> Result<SnapshotIdResponse, BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&playlist_id, "playlist ID")?;
    let uris = validate_playlist_uris(&uris)?;
    let mut body = serde_json::Map::new();
    body.insert("uris".into(), json!(uris));
    if let Some(position) = position {
        if position < 0 || position > 1_000_000 {
            return Err(BridgeError::validation(
                "That playlist position is out of range.",
            ));
        }
        body.insert("position".into(), json!(position));
    }
    backend::api_json::<SnapshotIdResponse>(
        &state,
        &app,
        Method::POST,
        &format!("/v1/catalog/playlists/{id}/items"),
        &[],
        Some(Value::Object(body)),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn playlist_remove_items(
    app: AppHandle,
    state: Host<'_>,
    playlist_id: String,
    uris: Vec<String>,
    snapshot_id: Option<String>,
) -> Result<SnapshotIdResponse, BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&playlist_id, "playlist ID")?;
    let uris = validate_playlist_uris(&uris)?;
    let mut body = serde_json::Map::new();
    body.insert("uris".into(), json!(uris));
    if let Some(snapshot) = snapshot_id.filter(|s| !s.is_empty()) {
        if snapshot.len() > 200 || snapshot.chars().any(char::is_control) {
            return Err(BridgeError::validation(
                "That playlist snapshot is not valid.",
            ));
        }
        body.insert("snapshot_id".into(), Value::String(snapshot));
    }
    backend::api_json::<SnapshotIdResponse>(
        &state,
        &app,
        Method::DELETE,
        &format!("/v1/catalog/playlists/{id}/items"),
        &[],
        Some(Value::Object(body)),
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn playlist_reorder_items(
    app: AppHandle,
    state: Host<'_>,
    playlist_id: String,
    range_start: i64,
    insert_before: i64,
    range_length: Option<i64>,
    snapshot_id: Option<String>,
) -> Result<SnapshotIdResponse, BridgeError> {
    let state = host(&state);
    let id = validate_token_id(&playlist_id, "playlist ID")?;
    if !(0..=1_000_000).contains(&range_start) || !(0..=1_000_000).contains(&insert_before) {
        return Err(BridgeError::validation(
            "That playlist position is out of range.",
        ));
    }
    let mut body = serde_json::Map::new();
    body.insert("range_start".into(), json!(range_start));
    body.insert("insert_before".into(), json!(insert_before));
    if let Some(length) = range_length {
        if !(1..=100).contains(&length) {
            return Err(BridgeError::validation(
                "That reorder length is out of range.",
            ));
        }
        body.insert("range_length".into(), json!(length));
    }
    if let Some(snapshot) = snapshot_id.filter(|s| !s.is_empty()) {
        if snapshot.len() > 200 || snapshot.chars().any(char::is_control) {
            return Err(BridgeError::validation(
                "That playlist snapshot is not valid.",
            ));
        }
        body.insert("snapshot_id".into(), Value::String(snapshot));
    }
    backend::api_json::<SnapshotIdResponse>(
        &state,
        &app,
        Method::PUT,
        &format!("/v1/catalog/playlists/{id}/items"),
        &[],
        Some(Value::Object(body)),
    )
    .await
}

// ---------------------------------------------------------------------------
// Connect handoff, history, settings and visualiser
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
pub async fn connect_devices(
    app: AppHandle,
    state: Host<'_>,
) -> Result<ConnectDevicesResponse, BridgeError> {
    let state = host(&state);
    backend::api_json::<ConnectDevicesResponse>(
        &state,
        &app,
        Method::GET,
        "/v1/playback/connect-devices",
        &[],
        None,
    )
    .await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn handoff(
    app: AppHandle,
    state: Host<'_>,
    device_id: String,
    play: Option<bool>,
) -> Result<(), BridgeError> {
    let state = host(&state);
    let device_id = validate_token_id(&device_id, "Spotify Connect device")?;
    let body = json!({ "device_id": device_id, "play": play });
    backend::api_empty(
        &state,
        &app,
        Method::POST,
        "/v1/playback/handoff",
        &[],
        Some(body),
    )
    .await?;
    state.toast(&app, "success", "Playback moved.");
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn history_list(
    app: AppHandle,
    state: Host<'_>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<HistoryPage, BridgeError> {
    let state = host(&state);
    let limit = limit.unwrap_or(50).clamp(1, 100);
    let offset = offset.unwrap_or(0).clamp(0, 1_000_000);
    let query = vec![("limit", limit.to_string()), ("offset", offset.to_string())];
    backend::api_json::<HistoryPage>(&state, &app, Method::GET, "/v1/history", &query, None).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn history_clear(app: AppHandle, state: Host<'_>) -> Result<(), BridgeError> {
    let state = host(&state);
    backend::api_empty(&state, &app, Method::DELETE, "/v1/history", &[], None).await?;
    state.emit(&app, "history://changed", json!({}));
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn settings_update(
    app: AppHandle,
    state: Host<'_>,
    settings: HarmoniaSettings,
) -> Result<HarmoniaSettings, BridgeError> {
    let state = host(&state);
    let updated_at = state.server_now_ms();
    let clean = state.set_settings_local(&app, settings, updated_at);
    state.send_ws(ClientMessage::SettingsUpdate {
        settings: clean.clone(),
    });
    Ok(clean)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn visualizer_set_active(
    app: AppHandle,
    state: Host<'_>,
    active: bool,
) -> Result<AudioStatus, BridgeError> {
    let state = host(&state);
    Ok(audio::set_local_active(&state, &app, active))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn lyrics_get(
    state: Host<'_>,
    track_name: String,
    artist_name: String,
    album_name: String,
    duration_ms: i64,
) -> Result<crate::lyrics::LyricsResult, BridgeError> {
    let state = host(&state);
    crate::lyrics::fetch(&state, &track_name, &artist_name, &album_name, duration_ms).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_check(app: AppHandle) -> Result<crate::updater::UpdateInfo, BridgeError> {
    crate::updater::check_for_update(&app).await
}

#[tauri::command(rename_all = "snake_case")]
pub async fn update_install(app: AppHandle, state: Host<'_>) -> Result<(), BridgeError> {
    let state = host(&state);
    crate::updater::install_update(&app, &state).await
}
