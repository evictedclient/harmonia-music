//! Synced settings document.
//!
//! Device-local secrets (Soloist API key, bearer tokens, backend URL) are
//! never part of this document. All fields have defaults so older clients can
//! decode newer documents; numeric controls are clamped on save and on use.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerMode {
    #[default]
    Spectrum,
    Bloom,
    Ribbon,
    Drift,
    Horizon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VisualizerPalette {
    #[default]
    Lantern,
    Tidal,
    Orchid,
    Coral,
    Mono,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualizerSettings {
    pub mode: VisualizerMode,
    pub palette: VisualizerPalette,
    /// 0.5..=2.0 multiplier applied to the analyser output; the desktop and
    /// iPhone renderers boost it by 3x.
    pub sensitivity: f32,
    /// 0.0..=0.95 temporal smoothing (higher is calmer).
    pub smoothing: f32,
    pub mirror: bool,
}

impl Default for VisualizerSettings {
    fn default() -> Self {
        Self {
            mode: VisualizerMode::Spectrum,
            palette: VisualizerPalette::Lantern,
            sensitivity: 1.0,
            smoothing: 0.72,
            mirror: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackSettings {
    /// Preferred Spotify Connect target for handoff, when available.
    pub default_connect_device_id: Option<String>,
    /// Start Soloist with the desktop app.
    pub launch_soloist_on_start: bool,
    pub seek_step_ms: u32,
    pub volume_step: u8,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            default_connect_device_id: None,
            launch_soloist_on_start: true,
            seek_step_ms: 15_000,
            volume_step: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub reduce_motion: bool,
    pub rail_collapsed: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            reduce_motion: false,
            rail_collapsed: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HarmoniaSettings {
    pub visualizer: VisualizerSettings,
    pub playback: PlaybackSettings,
    pub appearance: AppearanceSettings,
}

impl HarmoniaSettings {
    /// Clamp numeric fields and replace non-finite values with defaults.
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        self.visualizer.sensitivity =
            sane_range(self.visualizer.sensitivity, 0.5, 2.0, defaults.visualizer.sensitivity);
        self.visualizer.smoothing =
            sane_range(self.visualizer.smoothing, 0.0, 0.95, defaults.visualizer.smoothing);
        let seek = self.playback.seek_step_ms.clamp(5_000, 60_000);
        self.playback.seek_step_ms = seek;
        self.playback.volume_step = self.playback.volume_step.clamp(1, 20);
        if let Some(id) = &self.playback.default_connect_device_id {
            if id.len() > 128 || id.is_empty() {
                self.playback.default_connect_device_id = None;
            }
        }
        self
    }

    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

fn sane_range(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults() {
        let settings: HarmoniaSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, HarmoniaSettings::default());
        assert_eq!(settings.visualizer.mode, VisualizerMode::Spectrum);
    }

    #[test]
    fn sanitize_clamps_values() {
        let mut settings = HarmoniaSettings::default();
        settings.visualizer.sensitivity = f32::NAN;
        settings.visualizer.smoothing = 9.0;
        settings.playback.seek_step_ms = 1;
        settings.playback.volume_step = 99;
        let clean = settings.sanitized();
        assert_eq!(clean.visualizer.sensitivity, 1.0);
        assert_eq!(clean.visualizer.smoothing, 0.95);
        assert_eq!(clean.playback.seek_step_ms, 5_000);
        assert_eq!(clean.playback.volume_step, 20);
    }
}
