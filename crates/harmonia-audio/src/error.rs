//! Error type for audio configuration, playback capture and DSP.

use thiserror::Error;

/// Errors returned by `harmonia-audio`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AudioError {
    /// `AnalyzerConfig` dimensions are outside the supported range.
    #[error("invalid analyzer configuration: {0}")]
    InvalidConfig(String),
    /// Loopback capture was requested on a platform other than Windows.
    #[error("audio capture is only supported on Windows")]
    UnsupportedPlatform,
    /// Windows has no default render (output) endpoint.
    #[error("no default audio output device is available")]
    NoOutputDevice,
    /// WASAPI / COM reported an error.
    #[error("audio device error: {0}")]
    DeviceError(String),
    /// A capture thread could not be spawned.
    #[error("audio capture thread could not start: {0}")]
    ThreadStart(String),
    /// A capture thread stopped before it could initialise.
    #[error("audio capture stopped before it could start")]
    ThreadStopped,
}
