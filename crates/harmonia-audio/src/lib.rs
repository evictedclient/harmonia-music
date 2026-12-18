//! Harmonia audio analysis and capture.
//!
//! * [`Analyzer`] turns mono PCM chunks into [`SpectrumFrame`]s (64 log bands,
//!   128 waveform points, RMS, peak, energy and beat flag by default).
//! * [`start_process_loopback`] captures only one Windows process tree with
//!   WASAPI process loopback and invokes a callback at ~30 fps. On other
//!   platforms it returns [`AudioError::UnsupportedPlatform`]. The pure DSP
//!   builds everywhere, including the iOS static library.
//!
//! Audio is processed in memory only. Nothing is written to disk or uploaded.

mod analyzer;
mod error;
mod loopback;

pub use analyzer::{Analyzer, AnalyzerConfig, SpectrumFrame, FFT_SIZE};
pub use error::AudioError;
pub use loopback::{start_process_loopback, LoopbackHandle};

#[cfg(target_os = "windows")]
mod loopback_windows;
