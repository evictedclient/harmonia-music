//! Platform-neutral logic shared by desktop, backend and mobile clients.
//!
//! Only pure Rust lives here (no async runtime, no OS calls) so the crate can
//! be linked into the iOS static library and into the Windows application.

pub mod position;
pub mod queue;

pub use position::{estimate_position_ms, position_progress};
pub use queue::PlaybackQueue;
