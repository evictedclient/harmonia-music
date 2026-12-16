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
    Error {
        code: String,
        message: String,
    },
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
}
