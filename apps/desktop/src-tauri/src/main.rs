// Harmonia desktop host. Prevents an extra console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod backend;
mod commands;
mod config;
mod error;
mod media_session;
mod soloist;
mod state;
mod updater;

use state::HostState;
use std::sync::Arc;
use tauri::Manager;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "harmonia_desktop=info,warn".into()),
        )
        .with_target(false)
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let state = HostState::load(&handle).map_err(|e| -> Box<dyn std::error::Error> {
                Box::new(std::io::Error::new(std::io::ErrorKind::Other, e))
            })?;
            app.manage(state.clone());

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
            commands::update_check,
            commands::update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Harmonia");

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
