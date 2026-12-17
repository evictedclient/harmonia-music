//! Short WASAPI loopback smoke check.
//!
//! Run on Windows with:
//!   cargo run -p harmonia-audio --example loopback_smoke
//!
//! Plays nothing itself. If audio is currently playing on the default output
//! (or another app/tone is active during the run), the peak and frame counts
//! show it; in silence the capture still produces decaying zero frames.

use harmonia_audio::{start_loopback, AnalyzerConfig, SpectrumFrame};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn main() {
    let frames = Arc::new(AtomicU64::new(0));
    let max_peak = Arc::new(Mutex::new(0.0f32));
    let max_energy = Arc::new(Mutex::new(0.0f32));
    let last = Arc::new(Mutex::new(None::<SpectrumFrame>));
    let beats = Arc::new(AtomicU64::new(0));

    let frames_cb = Arc::clone(&frames);
    let peak_cb = Arc::clone(&max_peak);
    let energy_cb = Arc::clone(&max_energy);
    let last_cb = Arc::clone(&last);
    let beats_cb = Arc::clone(&beats);

    let handle = match start_loopback(AnalyzerConfig::default(), move |frame: SpectrumFrame| {
        frames_cb.fetch_add(1, Ordering::Relaxed);
        if frame.beat {
            beats_cb.fetch_add(1, Ordering::Relaxed);
        }
        if let Ok(mut peak) = peak_cb.lock() {
            *peak = peak.max(frame.peak);
        }
        if let Ok(mut energy) = energy_cb.lock() {
            *energy = energy.max(frame.energy);
        }
        if let Ok(mut slot) = last_cb.lock() {
            *slot = Some(frame);
        }
    }) {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("loopback capture unavailable: {error}");
            return;
        }
    };

    // Let the thread run for ~1.5 s of wall time.
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_millis(1500) {
        if !handle.is_running() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    let was_running = handle.is_running();
    handle.stop();

    let count = frames.load(Ordering::Relaxed);
    let peak = *max_peak.lock().unwrap();
    let energy = *max_energy.lock().unwrap();
    let beat_count = beats.load(Ordering::Relaxed);
    let sample_rate = last
        .lock()
        .unwrap()
        .as_ref()
        .map(|frame| frame.sample_rate)
        .unwrap_or(0);
    println!(
        "loopback smoke: frames={count} running_at_stop={was_running} sample_rate={sample_rate} max_peak={peak:.4} max_energy={energy:.4} beats={beat_count}"
    );
    if count == 0 {
        eprintln!("warning: no frames arrived within 1.5 s");
    }
}
