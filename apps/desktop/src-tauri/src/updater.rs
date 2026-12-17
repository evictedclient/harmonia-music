//! Automatic updates through the official Tauri updater plugin.
//!
//! The release workflow signs the NSIS installer with the updater private key
//! and publishes `latest.json` on each GitHub release. The app checks once on
//! start-up (after a short delay) and every six hours; installing on Windows
//! launches the signed installer and exits the app, which then reopens.

use crate::error::BridgeError;
use crate::state::HostState;
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

const AUTO_CHECK_DELAY: Duration = Duration::from_secs(8);
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub available: bool,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub date: Option<String>,
}

fn check_error(err: impl std::fmt::Display) -> BridgeError {
    tracing::warn!(error = %err, "update check failed");
    BridgeError::new(
        "update_check_failed",
        "Could not check for updates. Check your connection and try again.",
    )
}

fn install_error(err: impl std::fmt::Display) -> BridgeError {
    tracing::warn!(error = %err, "update install failed");
    BridgeError::new(
        "update_failed",
        "The update could not be installed. Try again later.",
    )
}

pub async fn check_for_update(app: &AppHandle) -> Result<UpdateInfo, BridgeError> {
    let current_version = app.package_info().version.to_string();
    let updater = app.updater().map_err(check_error)?;
    let update = updater.check().await.map_err(check_error)?;
    Ok(match update {
        Some(update) => UpdateInfo {
            current_version: update.current_version.clone(),
            available: true,
            version: Some(update.version.clone()),
            notes: update.body.clone(),
            date: update.date.map(|date| date.to_string()),
        },
        None => UpdateInfo {
            current_version,
            available: false,
            version: None,
            notes: None,
            date: None,
        },
    })
}

pub async fn install_update(
    app: &AppHandle,
    state: &Arc<HostState>,
) -> Result<(), BridgeError> {
    let updater = app.updater().map_err(check_error)?;
    let Some(update) = updater.check().await.map_err(check_error)? else {
        return Ok(());
    };
    let bytes = update
        .download(|_chunk, _total| {}, || {})
        .await
        .map_err(install_error)?;
    // On Windows the installer exits this process with std::process::exit(0),
    // which skips the normal Tauri exit event. Stop Soloist first so it does
    // not stay alive as an orphan and block the next launch's Soloist.
    let _ = crate::soloist::stop(state, app).await;
    update.install(&bytes).map_err(install_error)?;
    // Windows exits inside install; on other platforms restart into the new build.
    app.restart();
}

/// Start the background auto-update loop. Network or endpoint errors are
/// logged and retried on the next interval; they never interrupt playback.
pub fn spawn_auto_check(app: AppHandle, state: Arc<HostState>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(AUTO_CHECK_DELAY).await;
        loop {
            match check_for_update(&app).await {
                Ok(info) if info.available => {
                    let version = info.version.unwrap_or_default();
                    let label = if version.is_empty() {
                        "Installing update…".to_string()
                    } else {
                        format!("Installing Harmonia {version}…")
                    };
                    state.toast(&app, "info", &label);
                    match install_update(&app, &state).await {
                        Ok(()) => {
                            // Windows exits inside download_and_install; other
                            // platforms restart inside install_update.
                        }
                        Err(_) => {
                            state.toast(
                                &app,
                                "warn",
                                "Update failed. Try again from Settings → Account.",
                            );
                        }
                    }
                }
                Ok(_) => {}
                Err(_) => {
                    // Silent automatic check; manual checks show the error.
                }
            }
            tokio::time::sleep(AUTO_CHECK_INTERVAL).await;
        }
    });
}
