//! Backend REST client, token lifecycle and synchronisation WebSocket loop.

use crate::audio;
use crate::config;
use crate::error::BridgeError;
use crate::state::{now_ms, HostState};
use futures_util::{SinkExt, StreamExt};
use harmonia_protocol::{
    ClientMessage, DeviceAuthStart, DeviceAuthStartRequest, DevicePollResponse, DeviceSummary,
    ErrorResponse, Platform, PlayerCommand, RefreshRequest, ServerMessage, TokenPair,
    MAX_WS_MESSAGE_BYTES,
};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;
use tokio::sync::mpsc;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

// ---------------------------------------------------------------------------
// Error and URL helpers
// ---------------------------------------------------------------------------

pub fn parse_error_body(status: u16, raw: &str) -> BridgeError {
    if let Ok(envelope) = serde_json::from_str::<ErrorResponse>(raw) {
        if !envelope.error.code.is_empty() && !envelope.error.message.is_empty() {
            return BridgeError::new(envelope.error.code, envelope.error.message);
        }
    }
    match status {
        401 => BridgeError::new("unauthorized", "Sign in again."),
        403 => BridgeError::new("forbidden", "This action is not allowed."),
        404 => BridgeError::new("not_found", "That item was not found."),
        413 => BridgeError::new("validation_error", "That request is too large."),
        429 => BridgeError::new("rate_limited", "Too many requests. Try again shortly."),
        500..=599 => BridgeError::new("upstream_error", "The backend had a problem. Try again."),
        _ => BridgeError::new("bad_request", "The backend rejected that request."),
    }
}

fn build_url(base: &str, path: &str, query: &[(&str, String)]) -> Result<Url, BridgeError> {
    let mut url = Url::parse(&format!("{base}{path}"))
        .map_err(|e| BridgeError::internal(format!("invalid backend URL: {e}")))?;
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (key, value) in query {
            pairs.append_pair(key, value);
        }
    }
    Ok(url)
}

fn http_to_ws(base: &str) -> Option<String> {
    let mut url = Url::parse(base).ok()?;
    let scheme = match url.scheme() {
        "https" => "wss",
        "http" => "ws",
        _ => return None,
    };
    url.set_scheme(scheme).ok()?;
    url.set_path("/v1/ws");
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

// ---------------------------------------------------------------------------
// Session lifecycle
// ---------------------------------------------------------------------------

pub fn adopt_token_pair(state: &HostState, app: &AppHandle, pair: TokenPair) {
    {
        let mut auth = state.auth.lock().expect("auth lock poisoned");
        auth.server_offset_ms = pair.server_time.saturating_sub(now_ms());
        auth.token = Some(pair.clone());
        auth.flow = None;
        auth.connecting = false;
        auth.error = None;
    }
    if let Err(err) = config::save_session(&pair) {
        tracing::warn!(error = %err, "could not persist session in Credential Manager");
        state.toast(
            app,
            "warn",
            "Signed in, but Windows Credential Manager could not save this session.",
        );
    }
    state.emit_auth(app);
}

pub fn clear_auth(state: &HostState, app: &AppHandle, error: Option<String>) {
    {
        let mut auth = state.auth.lock().expect("auth lock poisoned");
        auth.token = None;
        auth.flow = None;
        auth.flow_generation = auth.flow_generation.wrapping_add(1);
        auth.connecting = false;
        auth.error = error;
        auth.server_offset_ms = 0;
    }
    config::clear_session();
    {
        let mut ws = state.ws.lock().expect("ws lock poisoned");
        ws.generation = ws.generation.wrapping_add(1);
        ws.outbound = None;
        ws.connected = false;
        ws.revision = 0;
    }
    // Signing out or losing the session must stop local playback and clear
    // any now-playing entry shown by Windows and other apps. Local snapshot
    // publishing is guarded by the signed-in check, so late Soloist events
    // cannot bring the cleared track back.
    crate::soloist::pause_when_signed_out(app.clone());
    *state.playback.lock().expect("playback lock poisoned") = None;
    crate::media_session::clear();
    state.emit(app, "playback://snapshot", Option::<harmonia_protocol::PlaybackSnapshot>::None);
    audio::clear_requests(state, app);
    state.devices.lock().expect("devices lock poisoned").clear();
    state.emit(app, "devices://changed", Vec::<DeviceSummary>::new());
    state.reset_sync_state();
    state.emit(app, "sync://settings", state.sync_settings());
    state.emit(
        app,
        "sync://status",
        json!({ "online": false, "message": Value::Null }),
    );
    state.emit_auth(app);
}

fn fail_device_flow(state: &HostState, app: &AppHandle, generation: u64, message: String) {
    let mut auth = state.auth.lock().expect("auth lock poisoned");
    if auth.flow_generation != generation {
        return;
    }
    auth.flow = None;
    auth.connecting = false;
    auth.error = Some(message);
    drop(auth);
    state.emit_auth(app);
}

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

/// Refresh the Harmonia session once, serialized across concurrent callers.
/// On an authentication failure the local session is cleared and an error is
/// returned; on a network failure the session is kept so the next attempt can
/// succeed.
pub async fn refresh_session(
    state: &HostState,
    app: &AppHandle,
    force: bool,
) -> Result<String, BridgeError> {
    let _guard = state.refresh_lock.lock().await;
    let current = state
        .auth
        .lock()
        .expect("auth lock poisoned")
        .token
        .clone()
        .ok_or_else(BridgeError::not_signed_in)?;
    if !force && current.access_expires_at > now_ms() + 30_000 {
        return Ok(current.access_token);
    }

    let base = state.backend_url();
    let url = format!("{base}/v1/device/refresh");
    let response = state
        .http
        .post(&url)
        .json(&RefreshRequest {
            refresh_token: current.refresh_token.clone(),
        })
        .send()
        .await
        .map_err(|e| BridgeError::network(e.without_url()))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();

    if status.is_success() {
        let new_pair: TokenPair = serde_json::from_str(&text)
            .map_err(|e| BridgeError::internal(format!("refresh response: {e}")))?;
        // The user may have signed out while the request was in flight.
        let still_same = {
            let auth = state.auth.lock().expect("auth lock poisoned");
            auth.token
                .as_ref()
                .map(|pair| {
                    pair.device.id == current.device.id
                        && pair.refresh_token == current.refresh_token
                })
                .unwrap_or(false)
        };
        if !still_same {
            return Err(BridgeError::not_signed_in());
        }
        let access = new_pair.access_token.clone();
        adopt_token_pair(state, app, new_pair);
        return Ok(access);
    }

    if matches!(
        status,
        StatusCode::UNAUTHORIZED
            | StatusCode::BAD_REQUEST
            | StatusCode::FORBIDDEN
            | StatusCode::GONE
    ) {
        clear_auth(
            state,
            app,
            Some("Your session has expired. Sign in again.".into()),
        );
        return Err(BridgeError::new(
            "unauthorized",
            "Your session has expired. Sign in again.",
        ));
    }

    let err = parse_error_body(status.as_u16(), &text);
    Err(err)
}

/// Apply sync mode / chosen playback device locally. When another device (the
/// iPhone) is chosen for Spotify, Soloist is paused and then stopped so mobile
/// Spotify does not connect back to this PC; when this PC is chosen again (or
/// sync turns off), Soloist restarts and the local snapshot is shared when
/// appropriate.
pub async fn apply_sync_settings(
    app: &AppHandle,
    state: &Arc<HostState>,
    settings: harmonia_protocol::SyncSettings,
) {
    let old = state.sync_settings();
    let local_id = state.local_device_id();
    let is_local = |device: Option<&str>| match device {
        None => true,
        Some(id) => local_id.as_deref() == Some(id),
    };
    let chosen_local = is_local(settings.playback_device_id.as_deref());
    let old_chosen_local = is_local(old.playback_device_id.as_deref());
    let chosen_other = !chosen_local;
    let local_visible = !settings.sync_enabled || chosen_local;
    let was_local_visible = !old.sync_enabled || old_chosen_local;
    state.set_sync_controls(app, &settings);

    if chosen_other {
        if settings.sync_enabled && was_local_visible && local_id.is_some() {
            // Another device plays the shared session; quiet Soloist first.
            let _ = state
                .execute_local_command(&PlayerCommand::Pause)
                .await;
        }
        let running = matches!(
            state.soloist.lock().await.status.state,
            crate::state::SoloistState::Running | crate::state::SoloistState::Starting
        );
        if running {
            // Stop the Harmonia-managed Soloist process. Its Spotify Connect
            // device disappears and mobile Spotify plays on the phone itself.
            // Soloist that Harmonia did not start is never killed.
            let _ = crate::soloist::stop(state, app).await;
            state
                .soloist_suspended
                .store(true, std::sync::atomic::Ordering::Relaxed);
            *state
                .local_playback
                .lock()
                .expect("local playback lock poisoned") = None;
            state.set_displayed_playback(app, None);
        } else if settings.sync_enabled && was_local_visible {
            state.set_displayed_playback(app, None);
        }
    } else {
        if local_visible && !was_local_visible {
            // Switching back to this PC (or turning sync off): show local state.
            let local = state
                .local_playback
                .lock()
                .expect("local playback lock poisoned")
                .clone();
            state.set_displayed_playback(app, local.clone());
            if settings.sync_enabled {
                if let Some(snapshot) = local {
                    state.publish_local_snapshot(app, snapshot);
                }
            }
        } else if settings.sync_enabled && local_visible && !old.sync_enabled {
            // Sync just turned on with this PC chosen: share what is playing now.
            let local = state
                .local_playback
                .lock()
                .expect("local playback lock poisoned")
                .clone();
            if let Some(snapshot) = local {
                let owner_self = local_id.as_deref() == Some(snapshot.owner_device_id.as_str());
                if owner_self {
                    state.publish_local_snapshot(app, snapshot);
                }
            }
        }
        // Resume Soloist that was stopped when the phone became the player.
        // Run it off the WebSocket task so a slow start does not stall sync
        // traffic; `soloist::start` re-checks the chosen device itself and
        // clears the suspended flag only after that guard passes.
        let should_resume = state
            .soloist_suspended
            .load(std::sync::atomic::Ordering::Relaxed);
        if should_resume {
            let configured = {
                let config = state.config.lock().expect("config lock poisoned");
                config.soloist_binary_path.is_some() && config::load_soloist_key().is_some()
            };
            if configured {
                let state = state.clone();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = crate::soloist::start(&state, &app).await {
                        tracing::warn!(error = %err, "could not resume Soloist for this PC");
                    }
                });
            } else {
                state
                    .soloist_suspended
                    .store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    audio::reconcile_remote_capture(state, app);
}

pub async fn ensure_access_token(
    state: &HostState,
    app: &AppHandle,
) -> Result<String, BridgeError> {
    let pair = state
        .auth
        .lock()
        .expect("auth lock poisoned")
        .token
        .clone()
        .ok_or_else(BridgeError::not_signed_in)?;
    if pair.access_expires_at <= now_ms() + 30_000 {
        refresh_session(state, app, false).await
    } else {
        Ok(pair.access_token)
    }
}

// ---------------------------------------------------------------------------
// Generic REST request
// ---------------------------------------------------------------------------

async fn send_authorized(
    state: &HostState,
    app: &AppHandle,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<&Value>,
) -> Result<reqwest::Response, BridgeError> {
    let base = state.backend_url();
    let url = build_url(&base, path, query)?;
    let mut token = ensure_access_token(state, app).await?;

    for attempt in 0..2 {
        let mut request = state
            .http
            .request(method.clone(), url.clone())
            .bearer_auth(&token);
        if let Some(body) = body {
            request = request.json(body);
        }
        let response = request
            .send()
            .await
            .map_err(|e| BridgeError::network(e.without_url()))?;
        if response.status() == StatusCode::UNAUTHORIZED && attempt == 0 {
            token = refresh_session(state, app, true).await?;
            continue;
        }
        if response.status() == StatusCode::UNAUTHORIZED {
            clear_auth(
                state,
                app,
                Some("Your session has expired. Sign in again.".into()),
            );
            return Err(BridgeError::new(
                "unauthorized",
                "Your session has expired. Sign in again.",
            ));
        }
        return Ok(response);
    }
    Err(BridgeError::new("unauthorized", "Sign in again."))
}

pub async fn api_json<T: DeserializeOwned>(
    state: &HostState,
    app: &AppHandle,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
) -> Result<T, BridgeError> {
    let response = send_authorized(state, app, method, path, query, body.as_ref()).await?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(parse_error_body(status.as_u16(), &text));
    }
    serde_json::from_str::<T>(&text).map_err(|e| {
        BridgeError::new(
            "invalid_response",
            format!("Unexpected backend response: {e}"),
        )
    })
}

pub async fn api_empty(
    state: &HostState,
    app: &AppHandle,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
) -> Result<(), BridgeError> {
    let response = send_authorized(state, app, method, path, query, body.as_ref()).await?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let text = response.text().await.unwrap_or_default();
    Err(parse_error_body(status.as_u16(), &text))
}

// ---------------------------------------------------------------------------
// Device sign-in flow
// ---------------------------------------------------------------------------

pub async fn start_device_flow(
    state: &Arc<HostState>,
    app: &AppHandle,
) -> Result<DeviceAuthStart, BridgeError> {
    let base = state.backend_url();
    let device_name = {
        let config = state.config.lock().expect("config lock poisoned");
        config.soloist_device_name.clone()
    };
    let generation = {
        let mut auth = state.auth.lock().expect("auth lock poisoned");
        auth.flow_generation = auth.flow_generation.wrapping_add(1);
        auth.connecting = true;
        auth.error = None;
        auth.flow = None;
        auth.flow_generation
    };
    state.emit_auth(app);

    let url = format!("{base}/v1/auth/device/start");
    let response = match state
        .http
        .post(&url)
        .json(&DeviceAuthStartRequest {
            device_name,
            platform: Platform::Windows,
        })
        .send()
        .await
    {
        Ok(response) => response,
        Err(err) => {
            let bridge = BridgeError::network(err.without_url());
            fail_device_flow(state, app, generation, bridge.message.clone());
            return Err(bridge);
        }
    };
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        let bridge = parse_error_body(status.as_u16(), &text);
        fail_device_flow(state, app, generation, bridge.message.clone());
        return Err(bridge);
    }
    let start: DeviceAuthStart = serde_json::from_str(&text)
        .map_err(|e| BridgeError::internal(format!("device start response: {e}")))?;
    {
        let mut auth = state.auth.lock().expect("auth lock poisoned");
        if auth.flow_generation != generation {
            return Err(BridgeError::new("cancelled", "Sign-in was cancelled."));
        }
        auth.flow = Some(start.clone());
    }
    state.emit_auth(app);

    if let Ok(url) = config::normalize_open_url(&start.verification_url) {
        if let Err(err) = open::that(url) {
            tracing::warn!(error = %err, "could not open system browser for sign-in");
            state.toast(
                app,
                "info",
                "Open the sign-in page shown here in your browser to finish.",
            );
        }
    }

    let poll_state = state.clone();
    let poll_app = app.clone();
    let device_code = start.device_code.clone();
    let interval = start.interval.max(1) as u64;
    tauri::async_runtime::spawn(async move {
        poll_device_flow(poll_state, poll_app, generation, device_code, interval).await;
    });
    Ok(start)
}

async fn poll_device_flow(
    state: Arc<HostState>,
    app: AppHandle,
    generation: u64,
    device_code: String,
    mut interval_secs: u64,
) {
    let mut network_failures: u32 = 0;
    loop {
        tokio::time::sleep(Duration::from_secs(interval_secs.max(1))).await;
        {
            let auth = state.auth.lock().expect("auth lock poisoned");
            if auth.flow_generation != generation || auth.token.is_some() {
                return;
            }
        }
        let url = format!("{}/v1/auth/device/poll", state.backend_url());
        let response = match state
            .http
            .post(&url)
            .json(&json!({ "device_code": device_code }))
            .send()
            .await
        {
            Ok(response) => {
                network_failures = 0;
                response
            }
            Err(err) => {
                network_failures += 1;
                tracing::debug!(error = %err.without_url(), "device poll network error");
                if network_failures >= 3 {
                    let mut auth = state.auth.lock().expect("auth lock poisoned");
                    if auth.flow_generation == generation {
                        auth.error =
                            Some("Cannot reach the backend. Waiting for the connection…".into());
                        drop(auth);
                        state.emit_auth(&app);
                    }
                }
                interval_secs = 3;
                continue;
            }
        };
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if status.is_success() {
            match serde_json::from_str::<DevicePollResponse>(&text) {
                Ok(DevicePollResponse::Pending { interval }) => {
                    interval_secs = interval.max(1) as u64;
                }
                Ok(DevicePollResponse::SlowDown { interval }) => {
                    interval_secs = interval.max(1) as u64;
                }
                Ok(DevicePollResponse::Approved { token }) => {
                    let still_current = {
                        let auth = state.auth.lock().expect("auth lock poisoned");
                        auth.flow_generation == generation
                    };
                    if !still_current {
                        return;
                    }
                    adopt_token_pair(&state, &app, *token);
                    start_ws_task(app.clone(), state.clone());
                    return;
                }
                Err(err) => {
                    tracing::debug!(error = %err, "unexpected device poll body");
                    interval_secs = 3;
                }
            }
            continue;
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            interval_secs = (interval_secs + 2).max(4);
            continue;
        }
        if status.is_client_error() {
            let bridge = parse_error_body(status.as_u16(), &text);
            fail_device_flow(&state, &app, generation, bridge.message);
            return;
        }
        interval_secs = 3;
    }
}

// ---------------------------------------------------------------------------
// Synchronisation WebSocket
// ---------------------------------------------------------------------------

fn message_json(message: &ClientMessage) -> String {
    serde_json::to_string(message).unwrap_or_else(|_| "{}".to_string())
}

async fn ws_write<S>(sink: &mut S, message: &ClientMessage) -> Result<(), ()>
where
    S: SinkExt<Message> + Unpin,
{
    sink.send(Message::Text(message_json(message).into()))
        .await
        .map_err(|_| ())
}

pub fn start_ws_task(app: AppHandle, state: Arc<HostState>) {
    let generation = {
        let mut ws = state.ws.lock().expect("ws lock poisoned");
        ws.generation = ws.generation.wrapping_add(1);
        ws.outbound = None;
        ws.connected = false;
        ws.generation
    };
    tauri::async_runtime::spawn(async move {
        ws_loop(app, state, generation).await;
    });
}

async fn ws_loop(app: AppHandle, state: Arc<HostState>, generation: u64) {
    let mut backoff = 2u64;
    loop {
        {
            let ws = state.ws.lock().expect("ws lock poisoned");
            if ws.generation != generation {
                return;
            }
        }
        if state
            .auth
            .lock()
            .expect("auth lock poisoned")
            .token
            .is_none()
        {
            return;
        }

        let token = match ensure_access_token(&state, &app).await {
            Ok(token) => token,
            Err(err) => {
                if state
                    .auth
                    .lock()
                    .expect("auth lock poisoned")
                    .token
                    .is_none()
                {
                    return;
                }
                state.emit(
                    &app,
                    "sync://status",
                    json!({ "online": false, "message": err.message }),
                );
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(30);
                continue;
            }
        };
        let Some(ws_url) = http_to_ws(&state.backend_url()) else {
            return;
        };
        let mut request = match ws_url.as_str().into_client_request() {
            Ok(request) => request,
            Err(err) => {
                tracing::warn!(error = %err, "invalid WebSocket URL");
                return;
            }
        };
        let header_value = HeaderValue::from_str(&format!("Bearer {token}"));
        match header_value {
            Ok(value) => {
                request.headers_mut().insert("authorization", value);
            }
            Err(_) => return,
        }
        request.headers_mut().insert(
            "user-agent",
            HeaderValue::from_static(concat!("Harmonia-Desktop/", env!("CARGO_PKG_VERSION"))),
        );

        let connect_result = tokio::time::timeout(
            Duration::from_secs(10),
            tokio_tungstenite::connect_async(request),
        )
        .await;
        let stream = match connect_result {
            Ok(Ok((stream, _))) => stream,
            Ok(Err(err)) => {
                tracing::debug!(error = %err, "sync WebSocket connect failed");
                if state.ws.lock().expect("ws lock poisoned").generation != generation {
                    return;
                }
                let unauthorized = matches!(
                    &err,
                    tokio_tungstenite::tungstenite::Error::Http(response)
                        if response.status().as_u16() == 401
                );
                if unauthorized {
                    // The access token looked unexpired locally but the server
                    // rejected it (for example after this PC was removed from
                    // another device). Force a refresh; a revoked session is
                    // cleared by `refresh_session` instead of retrying forever.
                    match refresh_session(&state, &app, true).await {
                        Ok(_) => {
                            state.emit(
                                &app,
                                "sync://status",
                                json!({ "online": false, "message": "Reconnecting to the sync service." }),
                            );
                            tokio::time::sleep(Duration::from_secs(backoff)).await;
                            backoff = (backoff * 2).min(30);
                            continue;
                        }
                        Err(err) => {
                            if state
                                .auth
                                .lock()
                                .expect("auth lock poisoned")
                                .token
                                .is_none()
                            {
                                state.toast(
                                    &app,
                                    "warn",
                                    "This PC was disconnected. Sign in again to reconnect.",
                                );
                                return;
                            }
                            state.emit(
                                &app,
                                "sync://status",
                                json!({ "online": false, "message": err.message }),
                            );
                            tokio::time::sleep(Duration::from_secs(backoff)).await;
                            backoff = (backoff * 2).min(30);
                            continue;
                        }
                    }
                }
                state.emit(
                    &app,
                    "sync://status",
                    json!({ "online": false, "message": "Cannot reach the sync service. Retrying." }),
                );
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(30);
                continue;
            }
            Err(_) => {
                state.emit(
                    &app,
                    "sync://status",
                    json!({ "online": false, "message": "The sync service did not answer. Retrying." }),
                );
                tokio::time::sleep(Duration::from_secs(backoff)).await;
                backoff = (backoff * 2).min(30);
                continue;
            }
        };

        if state.ws.lock().expect("ws lock poisoned").generation != generation {
            let mut stream = stream;
            let _ = stream.close(None).await;
            return;
        }

        let (mut write, mut read) = stream.split();
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<ClientMessage>();
        let attached = {
            let mut ws = state.ws.lock().expect("ws lock poisoned");
            if ws.generation == generation {
                ws.outbound = Some(outbound_tx.clone());
                ws.connected = true;
                true
            } else {
                false
            }
        };
        if !attached {
            let _ = write.send(Message::Close(None)).await;
            return;
        }
        backoff = 2;
        state.emit(
            &app,
            "sync://status",
            json!({ "online": true, "message": Value::Null }),
        );
        state.emit_auth(&app);
        let _ = outbound_tx.send(ClientMessage::RequestSync);

        let mut heartbeat = tokio::time::interval(Duration::from_secs(25));
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        heartbeat.tick().await;

        loop {
            tokio::select! {
                outbound = outbound_rx.recv() => {
                    match outbound {
                        Some(message) => {
                            if ws_write(&mut write, &message).await.is_err() {
                                break;
                            }
                        }
                        None => {
                            let _ = write.send(Message::Close(None)).await;
                            break;
                        }
                    }
                }
                inbound = read.next() => {
                    match inbound {
                        Some(Ok(Message::Text(text))) => {
                            if text.len() > MAX_WS_MESSAGE_BYTES * 2 {
                                tracing::warn!("ignoring oversized backend WebSocket frame");
                                continue;
                            }
                            match serde_json::from_str::<ServerMessage>(text.as_str()) {
                                Ok(message) => handle_server_message(&app, &state, message).await,
                                Err(err) => tracing::debug!(error = %err, "ignoring unknown sync message"),
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => break,
                        Some(Ok(_)) => {}
                        Some(Err(err)) => {
                            tracing::debug!(error = %err, "sync WebSocket closed with error");
                            break;
                        }
                    }
                }
                _ = heartbeat.tick() => {
                    let ping = ClientMessage::Ping { nonce: now_ms().max(0) as u64 };
                    if ws_write(&mut write, &ping).await.is_err() {
                        break;
                    }
                }
            }
        }

        let still_current = {
            let mut ws = state.ws.lock().expect("ws lock poisoned");
            if ws.generation == generation {
                ws.outbound = None;
                ws.connected = false;
                true
            } else {
                false
            }
        };
        if !still_current {
            return;
        }
        audio::set_remote_active(&state, &app, false);
        state.emit(
            &app,
            "sync://status",
            json!({ "online": false, "message": "Connection lost. Reconnecting." }),
        );
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(30);
    }
}

async fn handle_server_message(app: &AppHandle, state: &Arc<HostState>, message: ServerMessage) {
    match message {
        ServerMessage::Hello {
            protocol_version,
            server_time,
            account,
            spotify,
            devices,
            latest_revision,
            ..
        } => {
            if protocol_version != harmonia_protocol::PROTOCOL_VERSION {
                state.toast(
                    app,
                    "warn",
                    "This app and your backend use different protocol versions. Update both.",
                );
            }
            state.set_server_time(server_time);
            let changed = {
                let mut auth = state.auth.lock().expect("auth lock poisoned");
                match auth.token.as_mut() {
                    Some(pair) => {
                        let changed = pair.spotify != spotify || pair.account != account;
                        pair.spotify = spotify.clone();
                        pair.account = account.clone();
                        changed
                    }
                    None => false,
                }
            };
            if changed {
                let saved = state.auth.lock().expect("auth lock poisoned").token.clone();
                if let Some(pair) = saved {
                    if let Err(err) = config::save_session(&pair) {
                        tracing::warn!(error = %err, "could not update stored session profile");
                    }
                }
                state.emit_auth(app);
            }
            state.ws.lock().expect("ws lock poisoned").revision = latest_revision;
            *state.devices.lock().expect("devices lock poisoned") = devices.clone();
            state.emit(app, "devices://changed", devices);
        }
        ServerMessage::Pong { .. } => {}
        ServerMessage::SyncState {
            playback,
            playback_revision,
            settings,
            settings_updated_at,
            sync_enabled,
            playback_device_id,
        } => {
            state.ws.lock().expect("ws lock poisoned").revision = playback_revision;
            let new_settings = harmonia_protocol::SyncSettings {
                sync_enabled,
                playback_device_id,
            };
            let old_settings = state.sync_settings();
            // When another device switches playback away from this PC, continue
            // the Spotify song it was playing on the newly chosen device. The
            // switch can come from the iPhone UI, so this cannot live only in
            // the Tauri `sync_set_device` command.
            let handoff_uri = if state.local_playback_visible() {
                crate::commands::local_spotify_track(state, true)
            } else {
                None
            };
            apply_sync_settings(app, state, new_settings.clone()).await;
            if new_settings.sync_enabled {
                if let Some(chosen) = new_settings.playback_device_id.as_deref() {
                    let changed = !old_settings.sync_enabled
                        || old_settings.playback_device_id.as_deref() != Some(chosen);
                    if changed {
                        crate::commands::handoff_spotify_to_device(state, chosen, handoff_uri);
                    }
                }
            }
            if let Some(snapshot) = playback {
                state.update_playback_remote(app, *snapshot, playback_revision);
                audio::reconcile_remote_capture(state, app);
            }
            let (local_settings, local_updated_at) = {
                let config = state.config.lock().expect("config lock poisoned");
                (config.settings.clone(), config.settings_updated_at)
            };
            if local_updated_at > settings_updated_at {
                // Local edits made while offline win on reconnect.
                state.send_ws(ClientMessage::SettingsUpdate {
                    settings: local_settings,
                });
            } else if settings_updated_at > local_updated_at || settings != local_settings {
                state.set_settings_local(app, settings, settings_updated_at);
            }
        }
        ServerMessage::PlaybackSnapshot { snapshot } => {
            let snapshot = *snapshot;
            let revision = snapshot.revision;
            state.ws.lock().expect("ws lock poisoned").revision = revision;
            state.update_playback_remote(app, snapshot, revision);
            audio::reconcile_remote_capture(state, app);
        }
        ServerMessage::PlaybackCommand {
            command_id,
            command,
            ..
        } => {
            // Ignore stale or misrouted remote commands while devices are
            // unsynced or while another device is chosen. Pause stays allowed
            // as a safe backstop when another device signs out.
            let allowed = state.sync_enabled()
                && (state.local_playback_visible() || matches!(&command, PlayerCommand::Pause));
            if !allowed {
                state.send_ws(ClientMessage::CommandResult {
                    command_id,
                    ok: false,
                    error: Some("This PC is not the chosen playback device.".into()),
                });
                return;
            }
            // Publish the predicted pause/resume state immediately; Soloist's
            // event confirms it a moment later. This removes the perceived
            // delay when the phone pauses or resumes the PC.
            let previous = state
                .playback
                .lock()
                .expect("playback lock poisoned")
                .clone();
            let predicted = state.optimistic_command_snapshot(&command);
            if let Some(snapshot) = predicted.clone() {
                state.publish_local_snapshot(app, snapshot);
            }
            let result = state.execute_local_command(&command).await;
            if result.is_err() && predicted.is_some() {
                // Soloist rejected the command: undo the predicted state.
                match previous {
                    Some(snapshot) => state.publish_local_snapshot(app, snapshot),
                    None => {
                        *state.playback.lock().expect("playback lock poisoned") = None;
                        crate::media_session::clear();
                        state.emit(
                            app,
                            "playback://snapshot",
                            Option::<harmonia_protocol::PlaybackSnapshot>::None,
                        );
                    }
                }
            }
            let (ok, error) = match result {
                Ok(()) => (true, None),
                Err(err) => (false, Some(err.message)),
            };
            state.send_ws(ClientMessage::CommandResult {
                command_id,
                ok,
                error,
            });
        }
        ServerMessage::CommandAck {
            command_id,
            ok,
            error,
        } => {
            state.emit(
                app,
                "playback://command_ack",
                json!({ "command_id": command_id, "ok": ok, "error": error }),
            );
        }
        ServerMessage::SettingsSnapshot {
            settings,
            updated_at,
        } => {
            state.set_settings_local(app, settings, updated_at);
        }
        ServerMessage::DevicesChanged { devices } => {
            let local_id = state.local_device_id();
            let signed_in = state
                .auth
                .lock()
                .expect("auth lock poisoned")
                .token
                .is_some();
            let removed_self = signed_in
                && local_id
                    .as_deref()
                    .is_some_and(|id| !devices.iter().any(|device| device.id == id));
            if removed_self {
                clear_auth(
                    state,
                    app,
                    Some("This PC was disconnected. Sign in again to reconnect.".into()),
                );
                state.toast(app, "warn", "This PC was disconnected.");
                return;
            }
            // If the chosen playback device was revoked, fall back to this PC
            // so the shared session is not stuck pointing at a dead device.
            let sync = state.sync_settings();
            let chosen_missing = signed_in
                && sync.sync_enabled
                && match (sync.playback_device_id.as_deref(), local_id.as_deref()) {
                    (Some(chosen), Some(local)) => {
                        chosen != local
                            && !devices.iter().any(|device| device.id == chosen)
                            && devices.iter().any(|device| device.id == local)
                    }
                    _ => false,
                };
            *state.devices.lock().expect("devices lock poisoned") = devices.clone();
            state.emit(app, "devices://changed", devices);
            if chosen_missing {
                if let Some(local) = local_id {
                    match api_json::<harmonia_protocol::SyncSettings>(
                        state,
                        app,
                        Method::PUT,
                        "/v1/sync/device",
                        &[],
                        Some(json!({ "device_id": local })),
                    )
                    .await
                    {
                        Ok(settings) => apply_sync_settings(app, state, settings).await,
                        Err(err) => {
                            tracing::warn!(error = %err, "could not recover revoked playback device");
                        }
                    }
                }
            }
        }
        ServerMessage::DevicePaired { device } => {
            let is_self = state.local_device_id().as_deref() == Some(device.id.as_str());
            if !is_self {
                state.emit(app, "pairing://claimed", device.clone());
                state.toast(app, "success", &format!("{} linked.", device.name));
            }
        }
        ServerMessage::DeviceOnline { device_id, online } => {
            let devices = {
                let mut list = state.devices.lock().expect("devices lock poisoned");
                if let Some(device) = list.iter_mut().find(|d| d.id == device_id) {
                    device.online = online;
                }
                list.clone()
            };
            state.emit(app, "devices://changed", devices);
        }
        ServerMessage::VisualizerWatchState { active } => {
            audio::set_remote_active(state, app, active);
        }
        ServerMessage::VisualizerFrame { .. } => {
            // Other devices' visualiser frames are for phones watching this
            // PC; the desktop stage uses its own local audio capture.
        }
        ServerMessage::HistoryStored { .. } => {
            state.emit(app, "history://changed", json!({}));
        }
        ServerMessage::Error { code, message } => {
            tracing::debug!(code = %code, "backend sent an error frame");
            let text: String = message.chars().take(240).collect();
            state.toast(app, "warn", &text);
        }
    }
}

// ---------------------------------------------------------------------------
// History helper used by the Soloist event handler
// ---------------------------------------------------------------------------

pub fn send_history_append(
    state: &HostState,
    track: harmonia_protocol::Track,
    played_at: i64,
) -> bool {
    state.send_ws(ClientMessage::HistoryAppend {
        entry: harmonia_protocol::HistoryAppend { track, played_at },
    })
}
