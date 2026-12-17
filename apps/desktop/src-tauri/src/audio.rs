//! Visualiser capture controller. WASAPI loopback runs on its own thread in
//! `harmonia-audio`; frames are emitted to the UI only while requested.

use crate::state::{AudioStatus, HostState};
use harmonia_audio::{start_loopback, AnalyzerConfig, AudioError, SpectrumFrame};
use std::sync::Arc;
use tauri::AppHandle;

fn user_message(err: &AudioError) -> String {
    match err {
        AudioError::UnsupportedPlatform => {
            "Visuals are only available on Windows in this build.".into()
        }
        AudioError::NoOutputDevice => {
            "No audio output device was found. Playback is unaffected.".into()
        }
        AudioError::InvalidConfig(detail) => format!("Visualiser configuration error: {detail}"),
        AudioError::DeviceError(_) => {
            "Audio capture is not available on this output. Playback is unaffected.".into()
        }
        AudioError::ThreadStart(_) | AudioError::ThreadStopped => {
            "Visuals are paused because audio capture stopped. Playback is unaffected.".into()
        }
    }
}

pub fn set_active(state: &Arc<HostState>, app: &AppHandle, active: bool) -> AudioStatus {
    if !active {
        let (handle, status) = {
            let mut audio = state.audio.lock().expect("audio lock poisoned");
            audio.generation = audio.generation.wrapping_add(1);
            let handle = audio.handle.take();
            audio.status = AudioStatus {
                active: false,
                capturing: false,
                backend: "none".into(),
                message: None,
            };
            (handle, audio.status.clone())
        };
        // Drop/join outside the lock: the capture callback briefly locks the
        // same mutex to check its generation.
        drop(handle);
        state.emit(app, "audio://status", status.clone());
        return status;
    }

    let already_running = {
        let audio = state.audio.lock().expect("audio lock poisoned");
        audio.handle.is_some()
    };
    if already_running {
        return state.audio.lock().expect("audio lock poisoned").status.clone();
    }

    let generation = {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.generation = audio.generation.wrapping_add(1);
        audio.status = AudioStatus {
            active: true,
            capturing: false,
            backend: "none".into(),
            message: None,
        };
        audio.generation
    };

    let weak = Arc::downgrade(state);
    let callback_app = app.clone();
    let result = start_loopback(AnalyzerConfig::default(), move |frame: SpectrumFrame| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        let still_current = {
            let audio = state.audio.lock().expect("audio lock poisoned");
            audio.generation == generation
        };
        if still_current {
            state.emit(&callback_app, "visualizer://frame", frame);
        }
    });

    let status = match result {
        Ok(handle) => {
            let stale = {
                let mut audio = state.audio.lock().expect("audio lock poisoned");
                if audio.generation == generation {
                    audio.handle = Some(handle);
                    audio.status = AudioStatus {
                        active: true,
                        capturing: true,
                        backend: "wasapi_loopback".into(),
                        message: None,
                    };
                    false
                } else {
                    true
                }
            };
            if stale {
                // Capture was disabled while the thread was starting. The
                // handle was dropped when `stale` branch dropped `handle`
                // earlier only if not stored; ensure it is stored nowhere and
                // returns promptly.
                return state.audio.lock().expect("audio lock poisoned").status.clone();
            }
            state.audio.lock().expect("audio lock poisoned").status.clone()
        }
        Err(err) => {
            tracing::warn!(error = %err, "visualiser capture could not start");
            let message = user_message(&err);
            let mut audio = state.audio.lock().expect("audio lock poisoned");
            audio.status = AudioStatus {
                active: true,
                capturing: false,
                backend: "none".into(),
                message: Some(message.clone()),
            };
            audio.status.clone()
        }
    };

    state.emit(app, "audio://status", status.clone());
    if status.message.is_some() {
        state.toast(
            app,
            "warn",
            status
                .message
                .as_deref()
                .unwrap_or("Visuals are paused. Playback is unaffected."),
        );
    }
    status
}

/// Stop capture on shutdown without requiring the UI to call again.
pub fn shutdown(state: &Arc<HostState>) {
    let handle = {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.generation = audio.generation.wrapping_add(1);
        audio.handle.take()
    };
    drop(handle);
}
