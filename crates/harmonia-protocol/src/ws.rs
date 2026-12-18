//! Synchronisation WebSocket contract (`/v1/ws`).
//!
//! Authentication uses an `Authorization: Bearer <access_token>` header on the
//! upgrade request. Tokens must not be placed in the URL.
//!
//! Flow:
//! 1. Server sends `hello`, then `sync_state`.
//! 2. Any device may publish `playback_state`; the server stamps ownership
//!    from the authenticated connection and broadcasts `playback_snapshot`.
//! 3. A controller sends `remote_command`. The server routes `playback_command`
//!    to the target (or the last playback owner), wait for `command_result`
//!    from that device and relays `command_ack` to the controller.
//! 4. `settings_update` replaces the account settings document.

use crate::models::{
    AccountSummary, DeviceSummary, HistoryAppend, PlaybackSnapshot, PlayerCommand, SpotifyProfile,
    TokenPair,
};
use crate::settings::HarmoniaSettings;
use serde::{Deserialize, Serialize};

/// Number of frequency bands in a visualizer frame (matches the analyser).
pub const VISUALIZER_BAND_COUNT: usize = 64;
/// Number of waveform points in a visualizer frame (matches the analyser).
pub const VISUALIZER_WAVE_COUNT: usize = 128;

/// Baked visualizer binary format (served for uploaded library tracks).
/// Header (20 bytes, little-endian): magic `HMLV`, version u8, fps u8,
/// bands u8, waveform u8, frame_count u32, duration_ms u32, sample_rate u32.
/// Each frame is 196 bytes: 64 bands u8 (0..=255), 128 waveform i8 (-127..=127),
/// rms u8, peak u8, energy u8, flags u8 (bit 0 = beat).
pub const VISUALIZER_BAKED_MAGIC: [u8; 4] = *b"HMLV";
pub const VISUALIZER_BAKED_VERSION: u8 = 1;
pub const VISUALIZER_BAKED_FPS: u8 = 30;
pub const VISUALIZER_BAKED_HEADER_BYTES: usize = 20;
pub const VISUALIZER_BAKED_FRAME_BYTES: usize =
    VISUALIZER_BAND_COUNT + VISUALIZER_WAVE_COUNT + 4;
pub const VISUALIZER_BAKED_MAX_DURATION_MS: u32 = 60 * 60 * 1000;

/// One live audio-analysis frame relayed from a playback owner to watching
/// devices. Frames are ephemeral: the backend never stores or persists them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualizerFrame {
    pub bands: Vec<f32>,
    pub waveform: Vec<f32>,
    pub rms: f32,
    pub peak: f32,
    pub energy: f32,
    pub beat: bool,
    pub sample_rate: u32,
}

/// Messages sent by desktop, iOS or test clients.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Ping {
        nonce: u64,
    },
    RequestSync,
    PlaybackState {
        snapshot: PlaybackSnapshot,
    },
    RemoteCommand {
        #[serde(default)]
        target_device_id: Option<String>,
        command_id: String,
        command: PlayerCommand,
    },
    CommandResult {
        command_id: String,
        ok: bool,
        #[serde(default)]
        error: Option<String>,
    },
    SettingsUpdate {
        settings: HarmoniaSettings,
    },
    HistoryAppend {
        entry: HistoryAppend,
    },
    VisualizerWatch {
        active: bool,
    },
    VisualizerFrame {
        frame: VisualizerFrame,
    },
}

/// Messages sent by the backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Hello {
        protocol_version: u32,
        server_time: i64,
        account: AccountSummary,
        spotify: Option<SpotifyProfile>,
        current_device: DeviceSummary,
        devices: Vec<DeviceSummary>,
        latest_revision: u64,
    },
    Pong {
        nonce: u64,
    },
    SyncState {
        playback: Option<Box<PlaybackSnapshot>>,
        playback_revision: u64,
        settings: HarmoniaSettings,
        settings_updated_at: i64,
        /// Account sync mode; defaults to true for older servers.
        #[serde(default = "default_sync_enabled")]
        sync_enabled: bool,
        /// Device chosen to play the shared session while synced.
        #[serde(default)]
        playback_device_id: Option<String>,
    },
    PlaybackSnapshot {
        snapshot: Box<PlaybackSnapshot>,
    },
    PlaybackCommand {
        command_id: String,
        from_device_id: String,
        from_device_name: String,
        command: PlayerCommand,
    },
    CommandAck {
        command_id: String,
        ok: bool,
        #[serde(default)]
        error: Option<String>,
    },
    SettingsSnapshot {
        settings: HarmoniaSettings,
        updated_at: i64,
    },
    DevicesChanged {
        devices: Vec<DeviceSummary>,
    },
    DevicePaired {
        device: DeviceSummary,
    },
    DeviceOnline {
        device_id: String,
        online: bool,
    },
    HistoryStored {
        id: String,
        played_at: i64,
    },
    VisualizerWatchState {
        active: bool,
    },
    VisualizerFrame {
        from_device_id: String,
        from_device_name: String,
        frame: Box<VisualizerFrame>,
        sent_at_ms: i64,
    },
    Error {
        code: String,
        message: String,
    },
}

pub(crate) fn default_sync_enabled() -> bool {
    true
}

/// Convenience: does this server message carry account settings?
impl ServerMessage {
    pub fn is_sync_terminal(&self) -> bool {
        matches!(self, ServerMessage::SyncState { .. })
    }
}

// Keep an explicit conversion helper used by tests and docs.
#[allow(dead_code)]
pub(crate) fn token_pair_spotify(pair: &TokenPair) -> Option<&SpotifyProfile> {
    pair.spotify.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_remote_command_shape() {
        let msg = ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "c1".into(),
            command: PlayerCommand::SetVolume { volume: 42 },
        };
        let json = serde_json::to_value(&msg).unwrap();
        assert_eq!(json["type"], "remote_command");
        assert_eq!(json["command"]["action"], "set_volume");
        assert_eq!(json["command"]["volume"], 42);
        let back: ClientMessage = serde_json::from_value(json).unwrap();
        assert_eq!(back, msg);
    }

    #[test]
    fn server_pong_round_trip() {
        let msg = ServerMessage::Pong { nonce: 7 };
        let json = serde_json::to_string(&msg).unwrap();
        let back: ServerMessage = serde_json::from_str(&json).unwrap();
        assert_eq!(back, msg);
    }

    #[test]
    fn visualizer_messages_use_documented_shapes() {
        let watch = ClientMessage::VisualizerWatch { active: true };
        let value = serde_json::to_value(&watch).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"type": "visualizer_watch", "active": true})
        );

        let frame = VisualizerFrame {
            bands: vec![0.5; VISUALIZER_BAND_COUNT],
            waveform: vec![-0.25; VISUALIZER_WAVE_COUNT],
            rms: 0.25,
            peak: 0.75,
            energy: 0.4,
            beat: true,
            sample_rate: 48_000,
        };
        let message = ClientMessage::VisualizerFrame {
            frame: frame.clone(),
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["type"], "visualizer_frame");
        assert_eq!(value["frame"]["sample_rate"], 48_000);
        assert_eq!(value["frame"]["beat"], true);
        let back: ClientMessage = serde_json::from_value(value).unwrap();
        assert_eq!(back, message);

        let relayed = ServerMessage::VisualizerFrame {
            from_device_id: "desktop".into(),
            from_device_name: "Studio PC".into(),
            frame: Box::new(frame),
            sent_at_ms: 1234,
        };
        let value = serde_json::to_value(&relayed).unwrap();
        assert_eq!(value["type"], "visualizer_frame");
        assert_eq!(value["from_device_id"], "desktop");
        assert_eq!(value["from_device_name"], "Studio PC");
        assert_eq!(value["sent_at_ms"], 1234);
        assert_eq!(value["frame"]["sample_rate"], 48_000);
        let back: ServerMessage = serde_json::from_value(value).unwrap();
        assert_eq!(back, relayed);

        let state = ServerMessage::VisualizerWatchState { active: true };
        let value = serde_json::to_value(&state).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"type": "visualizer_watch_state", "active": true})
        );
    }
}
