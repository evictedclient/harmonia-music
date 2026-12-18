//! WASAPI process loopback capture handle and platform dispatch.
//!
//! `start_process_loopback` spawns a dedicated capture thread. That thread owns
//! its COM apartment and audio client, captures render audio from one process
//! tree only, feeds mono samples into an [`Analyzer`], and calls `on_frame` at
//! roughly 30 frames per second. Dropping or calling [`LoopbackHandle::stop`]
//! asks the thread to exit and joins it.

use crate::{AnalyzerConfig, AudioError, SpectrumFrame};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

/// A running loopback capture thread.
pub struct LoopbackHandle {
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl LoopbackHandle {
    #[cfg(target_os = "windows")]
    pub(crate) fn new(stop: Arc<AtomicBool>, running: Arc<AtomicBool>, join: JoinHandle<()>) -> Self {
        Self {
            stop,
            running,
            join: Some(join),
        }
    }

    /// Ask the capture thread to stop and wait for it to exit.
    pub fn stop(mut self) {
        self.shutdown();
    }

    /// True while the capture thread is active and no stop was requested.
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst) && !self.stop.load(Ordering::SeqCst)
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

impl Drop for LoopbackHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Start capturing only the Windows audio rendered by `process_id` and its
/// child processes (WASAPI process loopback) and invoke `on_frame` at about
/// 30 fps. Other apps on the PC are not captured.
///
/// Returns once the capture client is initialized and running, or with an
/// [`AudioError`] when activation fails or the platform is not Windows.
///
/// The callback runs on the capture thread. Keep it short (for example,
/// forwarding frames through a channel or emitting an event). Avoid blocking
/// there: stopping the handle waits for the current callback to return.
#[cfg(target_os = "windows")]
pub fn start_process_loopback(
    process_id: u32,
    config: AnalyzerConfig,
    on_frame: impl FnMut(SpectrumFrame) + Send + 'static,
) -> Result<LoopbackHandle, AudioError> {
    crate::loopback_windows::start(process_id, config, on_frame)
}

/// Process loopback capture is only implemented on Windows; the DSP is portable.
#[cfg(not(target_os = "windows"))]
pub fn start_process_loopback(
    _process_id: u32,
    _config: AnalyzerConfig,
    _on_frame: impl FnMut(SpectrumFrame) + Send + 'static,
) -> Result<LoopbackHandle, AudioError> {
    Err(AudioError::UnsupportedPlatform)
}
