//! Canonical REST and domain models.
//!
//! JSON uses `snake_case` everywhere. Optional fields are omitted only when a
//! client asks serde to skip them; decoders must accept missing optional
//! fields because Spotify Development Mode omits several legacy fields.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

// ---------------------------------------------------------------------------
// Account, auth and devices
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Windows,
    Macos,
    Linux,
    Ios,
    Android,
    Web,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Windows => "windows",
            Platform::Macos => "macos",
            Platform::Linux => "linux",
            Platform::Ios => "ios",
            Platform::Android => "android",
            Platform::Web => "web",
        }
    }

    pub fn is_mobile(self) -> bool {
        matches!(self, Platform::Ios | Platform::Android)
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Platform {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "windows" => Ok(Platform::Windows),
            "macos" | "mac" => Ok(Platform::Macos),
            "linux" => Ok(Platform::Linux),
            "ios" => Ok(Platform::Ios),
            "android" => Ok(Platform::Android),
            "web" => Ok(Platform::Web),
            other => Err(format!("unsupported platform: {other}")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountSummary {
    pub id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpotifyProfile {
    pub id: String,
    pub display_name: String,
    pub image_url: Option<String>,
    /// Absent in Development Mode apps created after February 2026.
    #[serde(default)]
    pub product: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSummary {
    pub id: String,
    pub name: String,
    pub platform: Platform,
    pub online: bool,
    pub is_current: bool,
    pub created_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenPair {
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_at: i64,
    pub refresh_expires_at: i64,
    pub device: DeviceSummary,
    pub account: AccountSummary,
    pub spotify: Option<SpotifyProfile>,
    pub server_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeResponse {
    pub account: AccountSummary,
    pub spotify: Option<SpotifyProfile>,
    pub devices: Vec<DeviceSummary>,
    pub current_device_id: String,
    pub server_time: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceAuthStartRequest {
    pub device_name: String,
    pub platform: Platform,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceAuthStart {
    pub device_code: String,
    pub user_code: String,
    /// Open this URL in the system browser. It shows the matching code.
    pub verification_url: String,
    pub expires_in: u32,
    pub interval: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceAuthPollRequest {
    pub device_code: String,
}

/// Response from `POST /v1/auth/device/poll`.
///
/// The endpoint always answers `200` with this tagged body while the flow is
/// alive. Expired, denied and malformed flows use normal error responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DevicePollResponse {
    Pending { interval: u32 },
    SlowDown { interval: u32 },
    Approved { token: Box<TokenPair> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileAuthStartRequest {
    pub device_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileAuthStart {
    /// Open with `ASWebAuthenticationSession(callbackURLScheme: "harmonia")`.
    pub auth_url: String,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileAuthExchangeRequest {
    pub exchange_code: String,
    pub device_name: String,
    pub platform: Platform,
}

// ---------------------------------------------------------------------------
// QR pairing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingSessionRequest {
    /// Optional label for the desktop that creates the session.
    pub device_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingSession {
    pub id: String,
    /// `harmonia://pair?v=1&url=...&token=...` — encode this in the QR code.
    pub payload: String,
    /// Self-contained SVG for direct display. Do not log it.
    pub qr_svg: String,
    pub expires_at: i64,
    pub expires_in_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingClaimRequest {
    pub token: String,
    pub device_name: String,
    pub platform: Platform,
}

// ---------------------------------------------------------------------------
// Canonical music catalogue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRef {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub uri: String,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    pub album: AlbumRef,
    pub cover_url: Option<String>,
    pub duration_ms: u64,
    #[serde(default)]
    pub explicit: bool,
    #[serde(default)]
    pub preview_url: Option<String>,
    #[serde(default)]
    pub is_playable: Option<bool>,
}

impl Track {
    pub fn artist_line(&self) -> String {
        self.artists
            .iter()
            .map(|artist| artist.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistSummary {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    pub owner_name: String,
    pub cover_url: Option<String>,
    pub track_count: u32,
    pub public: bool,
    pub collaborative: bool,
    pub owned: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumSummary {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub artists: Vec<ArtistRef>,
    pub cover_url: Option<String>,
    pub release_date: String,
    pub total_tracks: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumDetail {
    pub album: AlbumSummary,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artist {
    pub id: String,
    pub uri: String,
    pub name: String,
    pub image_url: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtistDetail {
    pub artist: Artist,
    pub albums: Vec<AlbumSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistDetail {
    pub playlist: PlaylistSummary,
    pub tracks: Vec<Track>,
    /// False when Spotify does not disclose items (for example, a playlist
    /// the user does not own or collaborate on), or when the endpoint is
    /// unavailable to this app.
    pub items_available: bool,
    pub next_offset: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeFeed {
    pub display_name: String,
    #[serde(default)]
    pub playlists: Vec<PlaylistSummary>,
    #[serde(default)]
    pub recently_played: Vec<Track>,
    #[serde(default)]
    pub top_tracks: Vec<Track>,
    #[serde(default)]
    pub top_artists: Vec<Artist>,
    #[serde(default)]
    pub saved_albums: Vec<AlbumSummary>,
    /// Human-readable names of sections that Spotify refused for this app.
    #[serde(default)]
    pub unavailable: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResults {
    pub query: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub albums: Vec<AlbumSummary>,
    #[serde(default)]
    pub artists: Vec<Artist>,
    #[serde(default)]
    pub playlists: Vec<PlaylistSummary>,
    #[serde(default)]
    pub next_offset: Option<u32>,
    #[serde(default)]
    pub unavailable: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibrarySnapshot {
    #[serde(default)]
    pub playlists: Vec<PlaylistSummary>,
    #[serde(default)]
    pub liked_tracks: Vec<Track>,
    #[serde(default)]
    pub saved_albums: Vec<AlbumSummary>,
    #[serde(default)]
    pub followed_artists: Vec<Artist>,
    #[serde(default)]
    pub unavailable: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatePlaylistRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub public: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddPlaylistItemsRequest {
    pub uris: Vec<String>,
    #[serde(default)]
    pub position: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovePlaylistItemsRequest {
    pub uris: Vec<String>,
    #[serde(default)]
    pub snapshot_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReorderPlaylistItemsRequest {
    pub range_start: u32,
    pub insert_before: u32,
    #[serde(default)]
    pub range_length: Option<u32>,
    #[serde(default)]
    pub snapshot_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotIdResponse {
    #[serde(default)]
    pub snapshot_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryItemsRequest {
    pub uris: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedItemsResponse {
    pub saved: Vec<bool>,
}

// ---------------------------------------------------------------------------
// Playback
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Playing,
    Paused,
    Buffering,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackSource {
    Soloist,
    Connect,
    Local,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    Context,
    Track,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::Context,
            RepeatMode::Context => RepeatMode::Track,
            RepeatMode::Track => RepeatMode::Off,
        }
    }
}

impl FromStr for RepeatMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(RepeatMode::Off),
            "context" => Ok(RepeatMode::Context),
            "track" => Ok(RepeatMode::Track),
            other => Err(format!("invalid repeat mode: {other}")),
        }
    }
}

/// Server-clock position anchor. Interpolate locally between updates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct PositionAnchor {
    pub position_ms: u64,
    pub timestamp_ms: i64,
    pub speed: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextRef {
    pub uri: String,
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueEntry {
    pub uid: String,
    /// `context`, `queue` or `autoplay` (Soloist vocabulary); clients treat it
    /// as an opaque label.
    pub source: String,
    pub track: Track,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueSnapshot {
    #[serde(default)]
    pub previous: Vec<QueueEntry>,
    #[serde(default)]
    pub upcoming: Vec<QueueEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackSnapshot {
    pub owner_device_id: String,
    pub owner_device_name: String,
    pub source: PlaybackSource,
    pub status: PlaybackStatus,
    pub track: Option<Track>,
    pub context: Option<ContextRef>,
    pub position: PositionAnchor,
    pub volume: Option<u8>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub queue: QueueSnapshot,
    /// Filled by the backend when it stores or broadcasts the snapshot.
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub revision: u64,
}

impl Default for PlaybackSnapshot {
    fn default() -> Self {
        Self {
            owner_device_id: String::new(),
            owner_device_name: String::new(),
            source: PlaybackSource::None,
            status: PlaybackStatus::Idle,
            track: None,
            context: None,
            position: PositionAnchor::default(),
            volume: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            queue: QueueSnapshot::default(),
            updated_at: 0,
            revision: 0,
        }
    }
}

/// A remote-control action. Shared by WebSocket forwarding and local players.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum PlayerCommand {
    /// Resume playback, or start a track/album/playlist/episode URI.
    Play {
        #[serde(default)]
        uri: Option<String>,
    },
    Pause,
    Next,
    Previous,
    Seek { position_ms: u64 },
    SetVolume { volume: u8 },
    SetShuffle { enabled: bool },
    SetRepeat { mode: RepeatMode },
    /// Soloist inserts this as the next queued track.
    AddToQueue { uri: String },
    Activate,
    Deactivate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteCommandRequest {
    #[serde(default)]
    pub target_device_id: Option<String>,
    pub command_id: String,
    pub command: PlayerCommand,
}

// ---------------------------------------------------------------------------
// Spotify Connect (official apps / Soloist) used for mobile playback & handoff
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectDevice {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub device_type: Option<String>,
    pub is_active: bool,
    pub is_private_session: bool,
    pub is_restricted: bool,
    pub volume_percent: Option<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectDevicesResponse {
    pub devices: Vec<ConnectDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffRequest {
    /// Spotify Connect device id: an iPhone running the official Spotify app,
    /// or the desktop Soloist device.
    pub device_id: String,
    #[serde(default)]
    pub play: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayRequest {
    #[serde(default)]
    pub device_id: Option<String>,
    #[serde(default)]
    pub uris: Option<Vec<String>>,
    #[serde(default)]
    pub context_uri: Option<String>,
    #[serde(default)]
    pub offset_uri: Option<String>,
    #[serde(default)]
    pub position_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceScopedRequest {
    #[serde(default)]
    pub device_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeekRequest {
    #[serde(default)]
    pub device_id: Option<String>,
    pub position_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VolumeRequest {
    #[serde(default)]
    pub device_id: Option<String>,
    /// 0..=100.
    pub volume: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShuffleRequest {
    #[serde(default)]
    pub device_id: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepeatRequest {
    #[serde(default)]
    pub device_id: Option<String>,
    pub mode: RepeatMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueueAddRequest {
    #[serde(default)]
    pub device_id: Option<String>,
    pub uri: String,
}

/// Canonical Spotify Connect playback state returned by `GET /v1/player/state`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpotifyPlayerState {
    pub device: Option<ConnectDevice>,
    pub status: PlaybackStatus,
    pub track: Option<Track>,
    #[serde(default)]
    pub context_uri: Option<String>,
    pub position_ms: u64,
    pub timestamp_ms: i64,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub volume_percent: Option<u8>,
}

// ---------------------------------------------------------------------------
// History and sync extras
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryAppend {
    pub track: Track,
    /// Unix epoch milliseconds at which the track started or resumed.
    pub played_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub track: Track,
    pub played_at: i64,
    #[serde(default)]
    pub owner_device_id: Option<String>,
    #[serde(default)]
    pub owner_device_name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPage {
    pub entries: Vec<HistoryEntry>,
    pub total: u64,
}

// ---------------------------------------------------------------------------
// Sync mode and chosen playback device
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncModeRequest {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDeviceRequest {
    /// Device id that should be the shared playback device while synced.
    pub device_id: String,
}

/// Account sync controls shared by the desktop app and the iPhone app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSettings {
    /// True while devices share one playback session.
    pub sync_enabled: bool,
    /// Device chosen to play the shared session (PC or iPhone).
    #[serde(default)]
    pub playback_device_id: Option<String>,
}

// ---------------------------------------------------------------------------
// Server music library (uploaded songs + baked visualiser data)
// ---------------------------------------------------------------------------

/// A song uploaded to the Harmonia server. Its `uri` is `library:<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTrack {
    pub id: String,
    pub uri: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    pub duration_ms: u64,
    pub size_bytes: u64,
    /// Lower-case container extension: `mp3`, `m4a`, `mp4`, `wav`, `flac`.
    pub format: String,
    pub mime_type: String,
    pub sample_rate: u32,
    /// Frames per second of the baked visualiser data.
    pub visualizer_fps: u32,
    pub visualizer_frames: u32,
    pub created_at: i64,
    #[serde(default)]
    pub uploaded_by_device_name: Option<String>,
}

impl LibraryTrack {
    pub fn uri_for(id: &str) -> String {
        format!("library:{id}")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTracksResponse {
    pub tracks: Vec<LibraryTrack>,
    pub total: u32,
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorResponse {
    pub error: ErrorBody,
}

impl ErrorResponse {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            error: ErrorBody {
                code: code.into(),
                message: message.into(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_mode_cycles() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::Context);
        assert_eq!(RepeatMode::Context.next(), RepeatMode::Track);
        assert_eq!(RepeatMode::Track.next(), RepeatMode::Off);
        assert_eq!("track".parse::<RepeatMode>().unwrap(), RepeatMode::Track);
    }

    #[test]
    fn player_command_wire_shape() {
        let command = PlayerCommand::Seek { position_ms: 4200 };
        let json = serde_json::to_value(&command).unwrap();
        assert_eq!(json["action"], "seek");
        assert_eq!(json["position_ms"], 4200);
        let round: PlayerCommand = serde_json::from_value(json).unwrap();
        assert_eq!(round, command);
    }

    #[test]
    fn platform_parsing() {
        assert_eq!("IOS".parse::<Platform>().unwrap(), Platform::Ios);
        assert_eq!(Platform::Windows.to_string(), "windows");
        assert!("plan9".parse::<Platform>().is_err());
    }
}
