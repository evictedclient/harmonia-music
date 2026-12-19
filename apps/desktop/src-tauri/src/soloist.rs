//! Soloist process manager and event pipeline.
//!
//! Security notes:
//! - Soloist's API key is passed as a CLI flag only (the daemon has no config
//!   file or environment option). It is never logged or included in an error.
//! - The local WebSocket is bound to 127.0.0.1 with an OS-chosen port, and the
//!   port is discovered from the private data directory.
//! - Harmonia never bundles or redistributes Soloist.

use crate::backend::send_history_append;
use crate::config;
use crate::error::BridgeError;
use crate::state::{now_ms, HostState, SoloistState, SoloistStatus};
use harmonia_protocol::{PlaybackSource, PlaybackStatus, PlayerCommand};
use harmonia_spotify::soloist::{
    connect, wait_for_ws_endpoint, SoloistEvent, SoloistStateMapper,
};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::process::Command;

async fn read_soloist_version(binary: &str) -> Option<String> {
    let mut cmd = Command::new(binary);
    cmd.arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_secs(4), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .to_string();
    Some(first.chars().take(200).collect())
}

fn port_from_ws_url(url: &str) -> Option<u16> {
    let parsed = url::Url::parse(url).ok()?;
    parsed.port()
}

fn emit_status(app: &AppHandle, state: &HostState, status: &SoloistStatus) {
    state.emit(app, "soloist://status", status.clone());
}

/// Configure Soloist settings. `None` keeps the existing value. `Some("")`
/// clears the API key. Reconfigures a running process when needed and starts
/// Soloist when auto-launch is enabled and the setup is now complete.
pub async fn configure(
    state: &Arc<HostState>,
    app: &AppHandle,
    binary_path: Option<String>,
    api_key: Option<String>,
    device_name: Option<String>,
    auto_launch: Option<bool>,
) -> Result<SoloistStatus, BridgeError> {
    let mut changed_runtime = false;
    let mut clear_key = false;

    {
        let mut local = state.config.lock().expect("config lock poisoned");
        if let Some(path) = binary_path {
            let trimmed = path.trim().to_string();
            let next = if trimmed.is_empty() { None } else { Some(trimmed) };
            if next.as_deref() != local.soloist_binary_path.as_deref() {
                changed_runtime = true;
            }
            local.soloist_binary_path = next;
        }
        if let Some(name) = device_name {
            let clean = config::clean_device_name(&name)?;
            if clean != local.soloist_device_name {
                changed_runtime = true;
            }
            local.soloist_device_name = clean;
        }
        if let Some(auto) = auto_launch {
            local.soloist_auto_launch = auto;
        }
        if let Some(key) = api_key {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                clear_key = true;
                changed_runtime = true;
            } else if trimmed.len() > 4096 || trimmed.chars().any(|c| c.is_control()) {
                return Err(BridgeError::validation("That Soloist API key is not valid."));
            } else {
                config::save_soloist_key(trimmed)?;
                changed_runtime = true;
            }
        }
    }
    if clear_key {
        config::clear_soloist_key();
    }
    state.save_config()?;
    let auto_launch_enabled = state
        .config
        .lock()
        .expect("config lock poisoned")
        .soloist_auto_launch;

    let (was_running, was_expired) = {
        let mut soloist = state.soloist.lock().await;
        let config = state.config.lock().expect("config lock poisoned");
        soloist.status.binary_path = config.soloist_binary_path.clone();
        soloist.status.device_name = config.soloist_device_name.clone();
        soloist.status.api_key_set = config::load_soloist_key().is_some();
        soloist.mapper.set_device_name(config.soloist_device_name.clone());
        (
            soloist.status.state == SoloistState::Running || soloist.status.state == SoloistState::Starting,
            soloist.status.state == SoloistState::Expired,
        )
    };

    if was_running {
        stop_internal(state, app).await;
    }

    let (binary_ok, key_ok) = {
        let config = state.config.lock().expect("config lock poisoned");
        (
            config.soloist_binary_path.is_some(),
            config::load_soloist_key().is_some(),
        )
    };

    if binary_ok && key_ok {
        if was_running || (changed_runtime && !was_expired && auto_launch_enabled) {
            return start(state, app).await;
        }
        let mut soloist = state.soloist.lock().await;
        if soloist.status.state == SoloistState::NotConfigured {
            soloist.status.state = SoloistState::Stopped;
        }
        soloist.status.message = None;
        let status = soloist.status.clone();
        drop(soloist);
        emit_status(app, state, &status);
        return Ok(status);
    }

    let mut soloist = state.soloist.lock().await;
    soloist.status.state = SoloistState::NotConfigured;
    soloist.status.ws_port = None;
    soloist.status.message = Some("Add a Soloist executable and API key to finish setup.".into());
    let status = soloist.status.clone();
    drop(soloist);
    emit_status(app, state, &status);
    Ok(status)
}

pub async fn start(state: &Arc<HostState>, app: &AppHandle) -> Result<SoloistStatus, BridgeError> {
    // Serialize start attempts.
    let _start_guard = state.ws_connect_lock.lock().await;
    // While synced with another device chosen, Soloist must stay stopped so
    // mobile Spotify does not connect back to this PC.
    let chosen_other = {
        let sync = state.sync_settings();
        sync.sync_enabled
            && sync
                .playback_device_id
                .as_deref()
                .is_some_and(|id| state.local_device_id().as_deref() != Some(id))
    };
    if chosen_other {
        return Err(BridgeError::new(
            "not_chosen_device",
            "This PC is not the chosen playback device. Choose this PC under Play from first.",
        ));
    }
    state
        .soloist_suspended
        .store(false, std::sync::atomic::Ordering::Relaxed);
    stop_internal(state, app).await;

    let (binary_path, device_name, api_key) = {
        let config = state.config.lock().expect("config lock poisoned");
        (
            config.soloist_binary_path.clone(),
            config.soloist_device_name.clone(),
            config::load_soloist_key(),
        )
    };
    let Some(binary_path) = binary_path.filter(|p| !p.trim().is_empty()) else {
        let mut soloist = state.soloist.lock().await;
        soloist.status.state = SoloistState::NotConfigured;
        soloist.status.message = Some("Add your Soloist executable in Settings.".into());
        let status = soloist.status.clone();
        drop(soloist);
        emit_status(app, state, &status);
        return Ok(status);
    };
    let Some(api_key) = api_key else {
        let mut soloist = state.soloist.lock().await;
        soloist.status.state = SoloistState::NotConfigured;
        soloist.status.message = Some("Add your Spotify Soloist API key in Settings.".into());
        let status = soloist.status.clone();
        drop(soloist);
        emit_status(app, state, &status);
        return Ok(status);
    };
    let path = std::path::Path::new(&binary_path);
    if !path.is_file() {
        let mut soloist = state.soloist.lock().await;
        soloist.status.state = SoloistState::Error;
        soloist.status.message =
            Some("The Soloist executable was not found at that path.".into());
        let status = soloist.status.clone();
        drop(soloist);
        emit_status(app, state, &status);
        return Ok(status);
    }

    let version = read_soloist_version(&binary_path).await;
    let generation = {
        let mut soloist = state.soloist.lock().await;
        soloist.generation = soloist.generation.wrapping_add(1);
        soloist.status = SoloistStatus {
            state: SoloistState::Starting,
            device_name: device_name.clone(),
            binary_path: Some(binary_path.clone()),
            api_key_set: true,
            ws_port: None,
            version,
            expires_at: None,
            message: None,
        };
        soloist.mapper = SoloistStateMapper::new(device_name.clone());
        soloist.last_history_uri = None;
        soloist.generation
    };
    {
        let status = state.soloist.lock().await.status.clone();
        emit_status(app, state, &status);
    }

    // Remove stale runtime files from a previous crash before starting.
    let _ = std::fs::remove_file(state.paths.soloist_data_dir.join("ws.addr"));
    let _ = std::fs::remove_file(state.paths.soloist_data_dir.join("ws.port"));

    let mut command = Command::new(&binary_path);
    command
        .arg("-n")
        .arg(&device_name)
        .arg("-k")
        .arg(&api_key)
        .arg("--ws")
        .arg("127.0.0.1:0")
        .arg("-D")
        .arg(&state.paths.soloist_data_dir)
        .arg("-C")
        .arg(&state.paths.soloist_cache_dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    let child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            tracing::warn!(error = %err, "failed to spawn Soloist");
            let mut soloist = state.soloist.lock().await;
            if soloist.generation == generation {
                soloist.status.state = SoloistState::Error;
                soloist.status.message =
                    Some("Could not start Soloist. Check the executable path.".into());
            }
            let status = soloist.status.clone();
            drop(soloist);
            emit_status(app, state, &status);
            return Ok(status);
        }
    };
    let child_pid = child.id();
    {
        let mut soloist = state.soloist.lock().await;
        if soloist.generation != generation {
            drop(soloist);
            return Ok(status_snapshot_current(state).await);
        }
        soloist.child = Some(child);
    }
    if let Some(pid) = child_pid {
        state.set_soloist_pid(Some(pid));
        crate::audio::soloist_target_changed(state, app);
    }
    // Monitor process exit without holding the lock during waits.
    {
        let monitor_state = state.clone();
        let monitor_app = app.clone();
        tauri::async_runtime::spawn(async move {
            monitor_child(monitor_state, monitor_app, generation).await;
        });
    }

    // Wait for the local WebSocket endpoint to appear.
    let endpoint = match wait_for_ws_endpoint(&state.paths.soloist_data_dir, Duration::from_secs(12)).await {
        Ok(endpoint) => endpoint,
        Err(err) => {
            tracing::warn!(error = %err, "Soloist endpoint did not appear");
            stop_internal(state, app).await;
            let mut soloist = state.soloist.lock().await;
            if soloist.generation != generation {
                return Ok(soloist.status.clone());
            }
            soloist.status.state = SoloistState::Error;
            soloist.status.message = Some(
                "Soloist did not start its local socket. Check your Soloist build and API key."
                    .into(),
            );
            let status = soloist.status.clone();
            drop(soloist);
            emit_status(app, state, &status);
            return Ok(status);
        }
    };
    if state.soloist.lock().await.generation != generation {
        return Ok(status_snapshot_current(state).await);
    }

    let (handle, mut events) = match connect(&endpoint).await {
        Ok(pair) => pair,
        Err(err) => {
            tracing::warn!(error = %err, "failed to connect to Soloist WebSocket");
            stop_internal(state, app).await;
            let mut soloist = state.soloist.lock().await;
            if soloist.generation != generation {
                return Ok(soloist.status.clone());
            }
            soloist.status.state = SoloistState::Error;
            soloist.status.message = Some("Could not connect to Soloist's local socket.".into());
            let status = soloist.status.clone();
            drop(soloist);
            emit_status(app, state, &status);
            return Ok(status);
        }
    };
    let ws_port = port_from_ws_url(&endpoint);
    {
        // Re-check after the slow connect: the phone may have become chosen
        // while this start was waiting, in which case Soloist must not stay up.
        let sync = state.sync_settings();
        let blocked = sync.sync_enabled
            && sync
                .playback_device_id
                .as_deref()
                .is_some_and(|id| state.local_device_id().as_deref() != Some(id));
        if blocked {
            stop_internal(state, app).await;
            return Err(BridgeError::new(
                "not_chosen_device",
                "This PC is not the chosen playback device. Choose this PC under Play from first.",
            ));
        }
    }
    let status = {
        let mut soloist = state.soloist.lock().await;
        if soloist.generation != generation {
            drop(soloist);
            stop_internal(state, app).await;
            return Ok(status_snapshot_current(state).await);
        }
        soloist.handle = Some(handle.clone());
        soloist.status.state = SoloistState::Running;
        soloist.status.ws_port = ws_port;
        soloist.status.message = None;
        soloist.status.clone()
    };
    emit_status(app, state, &status);
    // Prime state and queue; Soloist also pushes state on connect when logged in.
    let _ = handle.send(&harmonia_spotify::soloist::SoloistCommand::GetState);
    let _ = handle.send(&harmonia_spotify::soloist::SoloistCommand::GetQueue { limit: None });

    let event_state = state.clone();
    let event_app = app.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = events.recv().await {
            {
                let soloist = event_state.soloist.lock().await;
                if soloist.generation != generation {
                    break;
                }
            }
            handle_soloist_event(&event_state, &event_app, generation, event).await;
        }
    });

    Ok(status)
}

async fn status_snapshot_current(state: &Arc<HostState>) -> SoloistStatus {
    state.soloist.lock().await.status.clone()
}

async fn monitor_child(state: Arc<HostState>, app: AppHandle, generation: u64) {
    loop {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let (exit, status, cleared_pid) = {
            let mut soloist = state.soloist.lock().await;
            if soloist.generation != generation {
                return;
            }
            let exit = match soloist.child.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(exit)) => Some(exit),
                    Ok(None) => None,
                    Err(_) => None,
                },
                None => return,
            };
            if let Some(exit) = exit {
                soloist.child = None;
                soloist.handle = None;
                let expired = exit.code() == Some(10);
                if expired {
                    soloist.status.state = SoloistState::Expired;
                    soloist.status.message = Some(
                        "This Soloist build has expired. Download a new build from Spotify and restart Soloist."
                            .into(),
                    );
                } else {
                    soloist.status.state = SoloistState::Error;
                    soloist.status.message = Some(match exit.code() {
                        Some(code) => format!("Soloist stopped unexpectedly (exit code {code})."),
                        None => "Soloist stopped unexpectedly.".into(),
                    });
                }
                soloist.status.ws_port = None;
                let status = soloist.status.clone();
                let cleared_pid = state.soloist_pid().is_some();
                if cleared_pid {
                    state.set_soloist_pid(None);
                }
                (true, Some(status), cleared_pid)
            } else {
                (false, None, false)
            }
        };
        if exit {
            if cleared_pid {
                crate::audio::soloist_target_changed(&state, &app);
            }
            if let Some(status) = status {
                emit_status(&app, &state, &status);
                if status.state == SoloistState::Expired {
                    state.toast(
                        &app,
                        "error",
                        "This Soloist build has expired. Download a new build from Spotify.",
                    );
                } else if let Some(message) = &status.message {
                    state.toast(&app, "error", message);
                }
            }
            return;
        }
    }
}

async fn stop_internal(state: &Arc<HostState>, app: &AppHandle) {
    let (child, was_running, cleared_pid) = {
        let mut soloist = state.soloist.lock().await;
        soloist.generation = soloist.generation.wrapping_add(1);
        let child = soloist.child.take();
        let was_running = matches!(
            soloist.status.state,
            SoloistState::Running | SoloistState::Starting
        );
        soloist.handle = None;
        let cleared_pid = state.soloist_pid().is_some();
        if cleared_pid {
            state.set_soloist_pid(None);
        }
        (child, was_running, cleared_pid)
    };
    if cleared_pid {
        crate::audio::soloist_target_changed(state, app);
    }
    if let Some(mut child) = child {
        let _ = child.kill().await;
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
    }
    if was_running {
        let status = {
            let mut soloist = state.soloist.lock().await;
            if matches!(
                soloist.status.state,
                SoloistState::Running | SoloistState::Starting
            ) {
                soloist.status.state = SoloistState::Stopped;
                soloist.status.ws_port = None;
                soloist.status.message = None;
            }
            soloist.status.clone()
        };
        emit_status(app, state, &status);
    }
}

pub async fn stop(state: &Arc<HostState>, app: &AppHandle) -> Result<SoloistStatus, BridgeError> {
    state
        .soloist_suspended
        .store(false, std::sync::atomic::Ordering::Relaxed);
    stop_internal(state, app).await;
    let mut soloist = state.soloist.lock().await;
    if matches!(
        soloist.status.state,
        SoloistState::Running | SoloistState::Starting
    ) {
        soloist.status.state = SoloistState::Stopped;
        soloist.status.ws_port = None;
        soloist.status.message = None;
    } else if soloist.status.state == SoloistState::Stopped {
        soloist.status.ws_port = None;
        soloist.status.message = None;
    }
    let status = soloist.status.clone();
    drop(soloist);
    emit_status(app, state, &status);
    Ok(status)
}

async fn handle_soloist_event(
    state: &Arc<HostState>,
    app: &AppHandle,
    generation: u64,
    event: SoloistEvent,
) {
    if let SoloistEvent::Error { message } = &event {
        let text: String = message.chars().take(240).collect();
        if !text.is_empty() {
            state.toast(app, "warn", &format!("Spotify Soloist: {text}"));
        }
        return;
    }
    if let SoloistEvent::AuthState { logged_in, .. } = &event {
        if !logged_in {
            state.toast(
                app,
                "info",
                "Soloist is waiting for Spotify login. Pick its device name in the Spotify app.",
            );
        }
    }

    let snapshot = {
        let mut soloist = state.soloist.lock().await;
        if soloist.generation != generation {
            return;
        }
        let Some(mut snapshot) = soloist.mapper.apply_event(&event) else {
            return;
        };
        if snapshot.owner_device_id.is_empty() {
            snapshot.owner_device_id = state.local_device_id().unwrap_or_default();
        }
        snapshot.source = PlaybackSource::Soloist;
        snapshot.updated_at = now_ms();
        snapshot.revision = 0;

        if snapshot.status == PlaybackStatus::Playing {
            if let Some(track) = snapshot.track.as_ref() {
                let is_new = soloist.last_history_uri.as_deref() != Some(track.uri.as_str());
                if is_new
                    && send_history_append(state, track.clone(), state.server_now_ms())
                {
                    soloist.last_history_uri = Some(track.uri.clone());
                }
            }
        }
        snapshot
    };

    state.publish_local_snapshot(app, snapshot);
    // Soloist may have just taken playback ownership back from the phone (or
    // this PC may have started playing). Re-check whether remote watchers need
    // capture and relay frames again so the phone shows live visuals.
    crate::audio::reconcile_remote_capture(state, app);
}

/// Ask a running Soloist to pause after sign-out, waiting for the Soloist lock
/// instead of skipping the pause when the lock is busy. Skips the pause if a
/// new session was signed in before the lock was acquired.
pub fn pause_when_signed_out(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<Arc<HostState>>() else {
            return;
        };
        let state = state.inner().clone();
        let signed_out = |state: &HostState| {
            state
                .auth
                .lock()
                .expect("auth lock poisoned")
                .token
                .is_none()
        };
        if !signed_out(&state) {
            return;
        }
        let soloist = state.soloist.lock().await;
        if !signed_out(&state) {
            return;
        }
        if let Some(handle) = soloist.handle.as_ref() {
            let _ = handle.send_player_command(&PlayerCommand::Pause);
        }
    });
}

/// Try to launch Soloist at startup when it is configured and auto-launch is on.
pub fn spawn_auto_launch(app: AppHandle, state: Arc<HostState>) {
    tauri::async_runtime::spawn(async move {
        let should = {
            let config = state.config.lock().expect("config lock poisoned");
            config.soloist_auto_launch
                && config.settings.playback.launch_soloist_on_start
                && config.soloist_binary_path.is_some()
                && config::load_soloist_key().is_some()
        };
        if !should {
            let mut soloist = state.soloist.lock().await;
            let config = state.config.lock().expect("config lock poisoned");
            soloist.status.device_name = config.soloist_device_name.clone();
            soloist.status.binary_path = config.soloist_binary_path.clone();
            soloist.status.api_key_set = config::load_soloist_key().is_some();
            return;
        }
        if let Err(err) = start(&state, &app).await {
            tracing::warn!(error = %err, "auto-launch of Soloist failed");
        }
    });
}

