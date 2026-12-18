// Harmonia desktop host. Prevents an extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod backend;
mod commands;
mod config;
mod error;
mod lyrics;
mod media_session;
mod single_instance;
mod soloist;
mod state;
mod tray;
mod updater;

use state::HostState;
use std::sync::Arc;
use tauri::{Manager, WindowEvent};

/// Ask DWM for the standard Windows 11 rounded window corners. The window is
/// undecorated with a system shadow (`decorations: false`, `shadow: true`),
/// so the whole window (custom title bar included) uses the same rounded
/// outline as a native app. Older Windows versions ignore the attribute.
fn round_window_corners(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
        };
        if let Ok(hwnd) = window.hwnd() {
            let preference = DWMWCP_ROUND;
            let hwnd = HWND(hwnd.0);
            let result = unsafe {
                DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_WINDOW_CORNER_PREFERENCE,
                    &preference as *const _ as *const core::ffi::c_void,
                    std::mem::size_of_val(&preference) as u32,
                )
            };
            if let Err(error) = result {
                tracing::debug!(%error, "could not request rounded window corners");
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "harmonia_desktop=info,warn".into()),
        )
        .with_target(false)
        .init();

    let instance = single_instance::acquire();
    if matches!(&instance, single_instance::Acquired::Secondary) {
        if single_instance::notify_existing() {
            tracing::debug!("another Harmonia instance is running; asked it to show its window");
        }
        return;
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    // Keep Harmonia, Soloist and the sync connection alive in
                    // the tray. Quit from the tray menu exits the app.
                    api.prevent_close();
                    let _ = window.hide();
                    // document.hidden does not change for a hidden Tauri
                    // window, so stop local capture here; remote watchers
                    // keep capture alive through their own request flag.
                    if let Some(state) = window.app_handle().try_state::<Arc<HostState>>() {
                        let state = state.inner().clone();
                        crate::audio::set_local_active(&state, window.app_handle(), false);
                    }
                    tracing::debug!("main window hidden to tray");
                }
            }
        })
        .setup(|app| {
            let handle = app.handle().clone();
            let state = HostState::load(&handle).map_err(|e| -> Box<dyn std::error::Error> {
                Box::new(std::io::Error::new(std::io::ErrorKind::Other, e))
            })?;
            app.manage(state.clone());
            tray::setup(&handle, state.clone())?;

            let signed_in = state
                .auth
                .lock()
                .expect("auth lock poisoned")
                .token
                .is_some();
            if signed_in {
                backend::start_ws_task(handle.clone(), state.clone());
            }
            soloist::spawn_auto_launch(handle.clone(), state.clone());
            updater::spawn_auto_check(handle.clone(), state.clone());
            if let Some(window) = app.get_webview_window("main") {
                round_window_corners(&window);
                if let Ok(hwnd) = window.hwnd() {
                    media_session::init(handle.clone(), hwnd.0 as isize);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_bootstrap,
            commands::save_backend_url,
            commands::auth_start_device_flow,
            commands::auth_cancel,
            commands::auth_logout,
            commands::pairing_create,
            commands::pairing_cancel,
            commands::device_unlink,
            commands::soloist_get_status,
            commands::soloist_configure,
            commands::pick_soloist_binary,
            commands::soloist_start,
            commands::soloist_stop,
            commands::open_external,
            commands::player_command,
            commands::sync_set_enabled,
            commands::sync_set_device,
            commands::catalog_home,
            commands::catalog_search,
            commands::catalog_library,
            commands::catalog_playlist,
            commands::catalog_album,
            commands::catalog_artist,
            commands::library_contains,
            commands::library_set_saved,
            commands::playlist_create,
            commands::playlist_add_items,
            commands::playlist_remove_items,
            commands::playlist_reorder_items,
            commands::connect_devices,
            commands::handoff,
            commands::history_list,
            commands::history_clear,
            commands::settings_update,
            commands::visualizer_set_active,
            commands::lyrics_get,
            commands::update_check,
            commands::update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Harmonia");

    if let single_instance::Acquired::Primary(listener) = instance {
        let handle = app.handle().clone();
        listener.listen(move || {
            let target = handle.clone();
            let _ = handle.run_on_main_thread(move || tray::show_main_window(&target));
        });
    }

    app.run(|app_handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<Arc<HostState>>() {
                let state = state.inner().clone();
                let handle = app_handle.clone();
                tauri::async_runtime::block_on(async move {
                    let _ = soloist::stop(&state, &handle).await;
                    audio::shutdown(&state);
                });
            }
        }
    });
}
