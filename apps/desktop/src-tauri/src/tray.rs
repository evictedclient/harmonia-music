//! System tray icon, background mode and tray playback controls.
//!
//! Closing the main window hides it instead of exiting, so Soloist playback,
//! the sync WebSocket and remote-control/visualiser relay keep running. The
//! tray icon restores the window and offers Play / Pause and Quit; Quit uses
//! `app.exit(0)` so the normal `RunEvent::Exit` cleanup stops Soloist and
//! audio capture.

use crate::error::BridgeError;
use crate::state::HostState;
use harmonia_protocol::{PlaybackStatus, PlayerCommand};
use std::sync::Arc;
use tauri::menu::{MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};

const TRAY_ID: &str = "harmonia-tray";
const MENU_SHOW: &str = "tray-show";
const MENU_TOGGLE: &str = "tray-toggle";
const MENU_QUIT: &str = "tray-quit";

/// Restore, unminimize and focus the main window, then tell the UI it is
/// visible so it can re-enable local capture only if a stage canvas exists.
pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit("window://shown", ());
}

/// Create the tray icon and its menu.
pub fn setup(app: &AppHandle, state: Arc<HostState>) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, MENU_SHOW, "Open Harmonia", true, None::<&str>)?;
    let toggle = MenuItem::with_id(app, MENU_TOGGLE, "Play / Pause", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Quit Harmonia", true, None::<&str>)?;
    let menu = MenuBuilder::new(app)
        .item(&show)
        .item(&toggle)
        .separator()
        .item(&quit)
        .build()?;

    let menu_state = state.clone();
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Harmonia — click to open. Music and phone sync keep running.")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            MENU_SHOW => show_main_window(app),
            MENU_TOGGLE => {
                let app = app.clone();
                let state = menu_state.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(err) = toggle_playback(&state).await {
                        tracing::warn!(error = %err.message, "tray play/pause failed");
                        state.toast(&app, "warn", &err.message);
                        // A toast in a hidden window would be invisible.
                        show_main_window(&app);
                    }
                });
            }
            MENU_QUIT => {
                tracing::debug!("quit requested from tray");
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Toggle play/pause on the active playback owner using the same routing as
/// the UI's `player_command` command (remote owner over the sync WebSocket,
/// otherwise local Soloist).
async fn toggle_playback(state: &Arc<HostState>) -> Result<(), BridgeError> {
    let command = {
        let playback = state.playback.lock().expect("playback lock poisoned");
        if playback.as_ref().map(|snapshot| snapshot.status) == Some(PlaybackStatus::Playing) {
            PlayerCommand::Pause
        } else {
            PlayerCommand::Play { uri: None }
        }
    };
    crate::commands::dispatch_player_command(state, command, None)
        .await
        .map(|_| ())
}
