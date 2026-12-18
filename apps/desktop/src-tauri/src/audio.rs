//! Visualiser capture controller. WASAPI process loopback runs on its own
//! thread in `harmonia-audio`, limited to Soloist's process tree so only the
//! song is captured. Frames are emitted to the UI and, when an iPhone is
//! watching, relayed to the backend WebSocket while capture is requested.

use crate::state::{AudioStatus, HostState};
use harmonia_audio::{
    start_process_loopback, AnalyzerConfig, AudioError, LoopbackHandle, SpectrumFrame,
};
use harmonia_protocol::{
    ClientMessage, VisualizerFrame, VISUALIZER_BAND_COUNT, VISUALIZER_WAVE_COUNT,
};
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
            "Visuals cannot capture Soloist audio. Playback is unaffected.".into()
        }
        AudioError::ThreadStart(_) | AudioError::ThreadStopped => {
            "Visuals are paused because audio capture stopped. Playback is unaffected.".into()
        }
    }
}

fn round3(value: f32) -> f32 {
    if value.is_finite() {
        (value * 1000.0).round() / 1000.0
    } else {
        0.0
    }
}

fn clamp_level(value: f32) -> f32 {
    if value.is_finite() {
        round3(value.clamp(0.0, 1.0))
    } else {
        0.0
    }
}

/// Convert an analyser frame into the smaller, rounded wire frame that is
/// relayed to other devices. The desktop UI keeps using the full-precision
/// frame directly.
fn wire_frame(frame: &SpectrumFrame) -> VisualizerFrame {
    let mut bands: Vec<f32> = frame
        .bands
        .iter()
        .take(VISUALIZER_BAND_COUNT)
        .map(|value| clamp_level(*value))
        .collect();
    bands.resize(VISUALIZER_BAND_COUNT, 0.0);
    let mut waveform: Vec<f32> = frame
        .waveform
        .iter()
        .take(VISUALIZER_WAVE_COUNT)
        .map(|value| {
            if value.is_finite() {
                round3(value.clamp(-1.0, 1.0))
            } else {
                0.0
            }
        })
        .collect();
    waveform.resize(VISUALIZER_WAVE_COUNT, 0.0);
    VisualizerFrame {
        bands,
        waveform,
        rms: clamp_level(frame.rms),
        peak: clamp_level(frame.peak),
        energy: clamp_level(frame.energy),
        beat: frame.beat,
        sample_rate: frame.sample_rate,
    }
}

/// Detach the current capture thread without emitting a status change. The
/// caller must drop the returned handle outside the audio lock.
fn take_handle(state: &HostState) -> Option<LoopbackHandle> {
    let mut audio = state.audio.lock().expect("audio lock poisoned");
    audio.generation = audio.generation.wrapping_add(1);
    audio.target_pid = None;
    audio.handle.take()
}

fn stop_capture(state: &HostState, app: &AppHandle) -> AudioStatus {
    let handle = take_handle(state);
    let status = {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.status = AudioStatus {
            active: false,
            capturing: false,
            backend: "none".into(),
            message: None,
        };
        audio.status.clone()
    };
    // Drop/join outside the lock: the capture callback briefly locks the
    // same mutex to check its generation.
    drop(handle);
    state.emit(app, "audio://status", status.clone());
    status
}

fn apply_requested(state: &Arc<HostState>, app: &AppHandle) -> AudioStatus {
    let desired = {
        let audio = state.audio.lock().expect("audio lock poisoned");
        audio.local_requested || audio.remote_requested
    };
    if !desired {
        return stop_capture(state, app);
    }

    let target_pid = state.soloist_pid();
    {
        let audio = state.audio.lock().expect("audio lock poisoned");
        if audio.handle.is_some() && audio.target_pid == target_pid {
            return audio.status.clone();
        }
    }

    // Drop any capture attached to a previous Soloist process.
    let old_handle = take_handle(state);
    drop(old_handle);

    let Some(process_id) = target_pid else {
        let status = {
            let mut audio = state.audio.lock().expect("audio lock poisoned");
            audio.status = AudioStatus {
                active: true,
                capturing: false,
                backend: "none".into(),
                message: Some("Visuals start when Soloist is running.".into()),
            };
            audio.status.clone()
        };
        state.emit(app, "audio://status", status.clone());
        return status;
    };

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
    let result = start_process_loopback(
        process_id,
        AnalyzerConfig::default(),
        move |frame: SpectrumFrame| {
            let Some(state) = weak.upgrade() else {
                return;
            };
            let (still_current, relay) = {
                let audio = state.audio.lock().expect("audio lock poisoned");
                (audio.generation == generation, audio.remote_requested)
            };
            if !still_current {
                return;
            }
            let wire = if relay {
                Some(wire_frame(&frame))
            } else {
                None
            };
            state.emit(&callback_app, "visualizer://frame", frame);
            if let Some(frame) = wire {
                state.send_ws(ClientMessage::VisualizerFrame { frame });
            }
        },
    );

    let status = match result {
        Ok(handle) => {
            let stale = {
                let mut audio = state.audio.lock().expect("audio lock poisoned");
                if audio.generation == generation {
                    audio.handle = Some(handle);
                    audio.target_pid = Some(process_id);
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
                return state
                    .audio
                    .lock()
                    .expect("audio lock poisoned")
                    .status
                    .clone();
            }
            state
                .audio
                .lock()
                .expect("audio lock poisoned")
                .status
                .clone()
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                process_id,
                "Soloist visualiser capture could not start"
            );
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

/// The local stage/canvas asks for capture. Capture keeps running while any
/// remote device is also watching.
pub fn set_local_active(state: &Arc<HostState>, app: &AppHandle, active: bool) -> AudioStatus {
    {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.local_requested = active;
    }
    apply_requested(state, app)
}

/// A remote device (the iPhone) asked for live visualiser frames. Capture is
/// enabled only while this PC owns playback, so another signed-in desktop does
/// not capture or relay its own audio to the phone.
pub fn set_remote_active(state: &Arc<HostState>, app: &AppHandle, active: bool) -> AudioStatus {
    {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.remote_wanted = active;
    }
    reconcile_remote_capture(state, app)
}

/// Re-check remote capture demand after playback ownership changes. Call this
/// whenever the synced playback snapshot changes.
pub fn reconcile_remote_capture(state: &Arc<HostState>, app: &AppHandle) -> AudioStatus {
    let wanted = {
        let audio = state.audio.lock().expect("audio lock poisoned");
        audio.remote_wanted
    };
    // Live visuals only relay while synced and this PC is the chosen player.
    let desired = wanted && state.sync_enabled() && state.local_playback_visible() && state.owns_playback();
    let changed = {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        if audio.remote_requested == desired {
            false
        } else {
            audio.remote_requested = desired;
            true
        }
    };
    if changed {
        apply_requested(state, app)
    } else {
        state
            .audio
            .lock()
            .expect("audio lock poisoned")
            .status
            .clone()
    }
}

/// Re-check capture after Soloist starts or stops so capture always follows
/// the current Soloist process (and only that process's audio).
pub fn soloist_target_changed(state: &Arc<HostState>, app: &AppHandle) -> AudioStatus {
    let desired = {
        let audio = state.audio.lock().expect("audio lock poisoned");
        audio.local_requested || audio.remote_requested
    };
    if desired {
        apply_requested(state, app)
    } else {
        state
            .audio
            .lock()
            .expect("audio lock poisoned")
            .status
            .clone()
    }
}

/// Reset both requesters and stop capture. Used on sign-out or session
/// revocation, where an `Arc<HostState>` is not available at every call site.
pub fn clear_requests(state: &HostState, app: &AppHandle) -> AudioStatus {
    {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.local_requested = false;
        audio.remote_requested = false;
        audio.remote_wanted = false;
    }
    stop_capture(state, app)
}

/// Stop capture on shutdown without requiring the UI to call again.
pub fn shutdown(state: &Arc<HostState>) {
    let handle = {
        let mut audio = state.audio.lock().expect("audio lock poisoned");
        audio.generation = audio.generation.wrapping_add(1);
        audio.local_requested = false;
        audio.remote_requested = false;
        audio.remote_wanted = false;
        audio.target_pid = None;
        audio.handle.take()
    };
    drop(handle);
}
