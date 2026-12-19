//! Process-wide host state shared by Tauri commands and background tasks.

use crate::config::{self, LocalConfig};
use harmonia_audio::LoopbackHandle;
use harmonia_protocol::{
    AccountSummary, ClientMessage, DeviceAuthStart, DeviceSummary, HarmoniaSettings,
    PlaybackSnapshot, PlaybackStatus, PlayerCommand, PositionAnchor, SpotifyProfile, SyncSettings,
    TokenPair, PRODUCT_VERSION, PROTOCOL_VERSION,
};
use harmonia_spotify::soloist::{SoloistHandle, SoloistStateMapper};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoloistState {
    NotConfigured,
    Stopped,
    Starting,
    Running,
    Expired,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SoloistStatus {
    pub state: SoloistState,
    pub device_name: String,
    pub binary_path: Option<String>,
    pub api_key_set: bool,
    pub ws_port: Option<u16>,
    pub version: Option<String>,
    pub expires_at: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioStatus {
    pub active: bool,
    pub capturing: bool,
    pub backend: String,
    pub message: Option<String>,
}

impl Default for AudioStatus {
    fn default() -> Self {
        Self {
            active: false,
            capturing: false,
            backend: "none".into(),
            message: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AuthState {
    pub signed_in: bool,
    pub account: Option<AccountSummary>,
    pub spotify: Option<SpotifyProfile>,
    pub device: Option<DeviceSummary>,
    pub backend_url: String,
    pub connecting: bool,
    pub flow: Option<DeviceAuthStart>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bootstrap {
    pub version: String,
    pub protocol_version: u32,
    pub backend_url: String,
    pub auth: AuthState,
    pub settings: HarmoniaSettings,
    pub soloist: SoloistStatus,
    pub audio: AudioStatus,
    pub playback: Option<PlaybackSnapshot>,
    pub playback_revision: u64,
    pub online: bool,
    pub local_device_id: Option<String>,
    pub local_device_name: String,
    pub has_saved_backend_url: bool,
    pub sync_enabled: bool,
    pub playback_device_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CommandOutcome {
    pub command_id: Option<String>,
    pub routed_to: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ToastPayload {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub soloist_data_dir: PathBuf,
    pub soloist_cache_dir: PathBuf,
}

impl AppPaths {
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("settings.json")
    }
}

#[derive(Debug, Default)]
pub struct AuthRuntime {
    pub token: Option<TokenPair>,
    /// Pending browser sign-in shown in the UI. Holds the device code, which is
    /// secret-like until it expires, so it is never logged.
    pub flow: Option<DeviceAuthStart>,
    pub flow_generation: u64,
    pub connecting: bool,
    pub error: Option<String>,
    pub server_offset_ms: i64,
}

pub struct WsRuntime {
    pub generation: u64,
    pub outbound: Option<mpsc::UnboundedSender<ClientMessage>>,
    pub connected: bool,
    pub revision: u64,
}

/// Account sync controls shared with the phone.
pub struct SyncRuntime {
    /// True while devices share one playback session.
    pub enabled: bool,
    /// Device chosen to play the shared session (this PC or the iPhone).
    pub playback_device_id: Option<String>,
}

impl Default for SyncRuntime {
    fn default() -> Self {
        Self {
            enabled: true,
            playback_device_id: None,
        }
    }
}

impl Default for WsRuntime {
    fn default() -> Self {
        Self {
            generation: 0,
            outbound: None,
            connected: false,
            revision: 0,
        }
    }
}

pub struct SoloistRuntime {
    pub generation: u64,
    pub handle: Option<SoloistHandle>,
    pub child: Option<tokio::process::Child>,
    pub mapper: SoloistStateMapper,
    pub status: SoloistStatus,
    pub last_history_uri: Option<String>,
}

pub struct AudioRuntime {
    pub generation: u64,
    pub handle: Option<LoopbackHandle>,
    /// Soloist process the running capture is attached to.
    pub target_pid: Option<u32>,
    pub status: AudioStatus,
    /// The local UI has a visible visualiser canvas.
    pub local_requested: bool,
    /// At least one other device is watching visualiser frames.
    pub remote_requested: bool,
    /// A remote watcher asked for frames; only honoured while this PC owns
    /// playback, so a second signed-in PC never captures/relays stale audio.
    pub remote_wanted: bool,
}

pub struct HostState {
    pub paths: AppPaths,
    pub http: reqwest::Client,
    pub config: Mutex<LocalConfig>,
    pub auth: Mutex<AuthRuntime>,
    pub refresh_lock: tokio::sync::Mutex<()>,
    pub ws_connect_lock: tokio::sync::Mutex<()>,
    pub ws: Mutex<WsRuntime>,
    /// Snapshot currently shown by the desktop UI and Windows media controls.
    pub playback: Mutex<Option<PlaybackSnapshot>>,
    /// Latest locally owned Soloist snapshot, kept while another device plays.
    pub local_playback: Mutex<Option<PlaybackSnapshot>>,
    pub sync: Mutex<SyncRuntime>,
    /// Last automatic Spotify handoff: (device id, track URI, sent at ms).
    /// Both the Tauri command and the `SyncState` broadcast can report the same
    /// device switch, so repeats for the same device and track are skipped.
    pub last_handoff: Mutex<Option<(String, String, i64)>>,
    pub devices: Mutex<Vec<DeviceSummary>>,
    pub soloist: tokio::sync::Mutex<SoloistRuntime>,
    /// PID of the Soloist process Harmonia started (0 when not running).
    pub soloist_pid: AtomicU32,
    /// True while Harmonia stopped Soloist so the iPhone can play Spotify
    /// without mobile Spotify connecting back to this PC.
    pub soloist_suspended: AtomicBool,
    /// App handle for background tasks that must start Soloist (unsynced PC
    /// playback recovery when the phone made Soloist step aside).
    pub app_handle: AppHandle,
    pub audio: Mutex<AudioRuntime>,
}

impl HostState {
    pub fn load(app: &AppHandle) -> Result<Arc<Self>, String> {
        let config_dir = app
            .path()
            .app_config_dir()
            .map_err(|e| format!("cannot resolve config directory: {e}"))?;
        let local_dir = app
            .path()
            .app_local_data_dir()
            .map_err(|e| format!("cannot resolve local data directory: {e}"))?;
        let paths = AppPaths {
            config_dir,
            soloist_data_dir: local_dir.join("soloist").join("data"),
            soloist_cache_dir: local_dir.join("soloist").join("cache"),
        };
        std::fs::create_dir_all(&paths.config_dir)
            .map_err(|e| format!("cannot create config directory: {e}"))?;
        std::fs::create_dir_all(&paths.soloist_data_dir)
            .map_err(|e| format!("cannot create Soloist data directory: {e}"))?;
        std::fs::create_dir_all(&paths.soloist_cache_dir)
            .map_err(|e| format!("cannot create Soloist cache directory: {e}"))?;

        let local_config = config::load_local_config(&paths.config_file());
        let token = config::load_session();
        let api_key_set = config::load_soloist_key().is_some();
        let device_name = local_config.soloist_device_name.clone();
        let binary_path = local_config.soloist_binary_path.clone();
        let soloist_state = if binary_path.is_some() && api_key_set {
            SoloistState::Stopped
        } else {
            SoloistState::NotConfigured
        };
        let soloist_status = SoloistStatus {
            state: soloist_state,
            device_name: device_name.clone(),
            binary_path,
            api_key_set,
            ws_port: None,
            version: None,
            expires_at: None,
            message: None,
        };
        let mut auth = AuthRuntime::default();
        if let Some(pair) = token {
            auth.server_offset_ms = pair.server_time - now_ms();
            auth.token = Some(pair);
        }

        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(25))
            .connect_timeout(std::time::Duration::from_secs(6))
            .user_agent(format!("Harmonia-Desktop/{PRODUCT_VERSION}"))
            .build()
            .map_err(|e| format!("cannot build HTTP client: {e}"))?;

        Ok(Arc::new(Self {
            paths,
            http,
            config: Mutex::new(local_config),
            auth: Mutex::new(auth),
            refresh_lock: tokio::sync::Mutex::new(()),
            ws_connect_lock: tokio::sync::Mutex::new(()),
            ws: Mutex::new(WsRuntime::default()),
            playback: Mutex::new(None),
            local_playback: Mutex::new(None),
            sync: Mutex::new(SyncRuntime::default()),
            last_handoff: Mutex::new(None),
            devices: Mutex::new(Vec::new()),
            soloist: tokio::sync::Mutex::new(SoloistRuntime {
                generation: 0,
                handle: None,
                child: None,
                mapper: SoloistStateMapper::new(device_name),
                status: soloist_status,
                last_history_uri: None,
            }),
            soloist_pid: AtomicU32::new(0),
            soloist_suspended: AtomicBool::new(false),
            app_handle: app.clone(),
            audio: Mutex::new(AudioRuntime {
                generation: 0,
                handle: None,
                target_pid: None,
                status: AudioStatus::default(),
                local_requested: false,
                remote_requested: false,
                remote_wanted: false,
            }),
        }))
    }

    pub fn backend_url(&self) -> String {
        let config = self.config.lock().expect("config lock poisoned");
        config.effective_backend_url()
    }

    pub fn auth_state(&self) -> AuthState {
        let backend_url = self.backend_url();
        let auth = self.auth.lock().expect("auth lock poisoned");
        AuthState {
            signed_in: auth.token.is_some(),
            account: auth.token.as_ref().map(|pair| pair.account.clone()),
            spotify: auth.token.as_ref().and_then(|pair| pair.spotify.clone()),
            device: auth.token.as_ref().map(|pair| pair.device.clone()),
            backend_url,
            connecting: auth.connecting,
            flow: auth.flow.clone(),
            error: auth.error.clone(),
        }
    }

    pub fn local_device_id(&self) -> Option<String> {
        self.auth
            .lock()
            .expect("auth lock poisoned")
            .token
            .as_ref()
            .map(|pair| pair.device.id.clone())
    }

    /// True when this desktop device is the account's current playback owner.
    pub fn owns_playback(&self) -> bool {
        let Some(local_id) = self.local_device_id() else {
            return false;
        };
        self.playback
            .lock()
            .expect("playback lock poisoned")
            .as_ref()
            .is_some_and(|snapshot| snapshot.owner_device_id == local_id)
    }

    /// Process id of the Soloist process Harmonia started, if it is running.
    pub fn soloist_pid(&self) -> Option<u32> {
        match self.soloist_pid.load(Ordering::SeqCst) {
            0 => None,
            pid => Some(pid),
        }
    }

    pub fn set_soloist_pid(&self, pid: Option<u32>) {
        self.soloist_pid.store(pid.unwrap_or(0), Ordering::SeqCst);
    }

    pub fn local_device_name(&self) -> String {
        let from_auth = self
            .auth
            .lock()
            .expect("auth lock poisoned")
            .token
            .as_ref()
            .map(|pair| pair.device.name.clone());
        match from_auth {
            Some(name) => name,
            None => self
                .config
                .lock()
                .expect("config lock poisoned")
                .soloist_device_name
                .clone(),
        }
    }

    pub fn server_offset_ms(&self) -> i64 {
        self.auth
            .lock()
            .expect("auth lock poisoned")
            .server_offset_ms
    }

    pub fn server_now_ms(&self) -> i64 {
        now_ms() + self.server_offset_ms()
    }

    pub fn set_server_time(&self, server_time: i64) {
        let mut auth = self.auth.lock().expect("auth lock poisoned");
        auth.server_offset_ms = server_time.saturating_sub(now_ms());
    }

    pub async fn bootstrap(&self) -> Bootstrap {
        let config = self.config.lock().expect("config lock poisoned").clone();
        let auth_state = self.auth_state();
        let online = self.ws.lock().expect("ws lock poisoned").connected;
        let playback = self
            .playback
            .lock()
            .expect("playback lock poisoned")
            .clone();
        let playback_revision = self.ws.lock().expect("ws lock poisoned").revision;
        let soloist = self.soloist.lock().await.status.clone();
        let audio = self
            .audio
            .lock()
            .expect("audio lock poisoned")
            .status
            .clone();
        let local_device_id = self.local_device_id();
        let local_device_name = self.local_device_name();
        let sync = self.sync_settings();
        Bootstrap {
            version: APP_VERSION.to_string(),
            protocol_version: PROTOCOL_VERSION,
            backend_url: config.effective_backend_url(),
            auth: auth_state,
            settings: config.settings,
            soloist,
            audio,
            playback,
            playback_revision,
            online,
            local_device_id,
            local_device_name,
            has_saved_backend_url: config.backend_url.is_some(),
            sync_enabled: sync.sync_enabled,
            playback_device_id: sync.playback_device_id,
        }
    }

    pub fn save_config(&self) -> Result<(), crate::error::BridgeError> {
        let config = self.config.lock().expect("config lock poisoned").clone();
        config::save_local_config(&self.paths.config_file(), &config)
    }

    pub fn emit<T: Clone + Serialize>(&self, app: &AppHandle, event: &str, payload: T) {
        emit_event(app, event, payload);
    }

    pub fn emit_auth(&self, app: &AppHandle) {
        self.emit(app, "auth://changed", self.auth_state());
    }

    pub fn toast(&self, app: &AppHandle, level: &str, message: &str) {
        self.emit(
            app,
            "toast://message",
            ToastPayload {
                level: level.to_string(),
                message: message.to_string(),
            },
        );
    }

    pub fn set_settings_local(
        &self,
        app: &AppHandle,
        settings: HarmoniaSettings,
        updated_at: i64,
    ) -> HarmoniaSettings {
        let clean = settings.sanitized();
        {
            let mut config = self.config.lock().expect("config lock poisoned");
            config.settings = clean.clone();
            config.settings_updated_at = updated_at;
        }
        if let Err(err) = self.save_config() {
            tracing::warn!(error = %err, "failed to persist settings");
        }
        self.emit(app, "settings://changed", clean.clone());
        clean
    }

    pub fn send_ws(&self, message: ClientMessage) -> bool {
        let ws = self.ws.lock().expect("ws lock poisoned");
        if !ws.connected {
            return false;
        }
        match &ws.outbound {
            Some(tx) => tx.send(message).is_ok(),
            None => false,
        }
    }

    // ------------------------------------------------------------------ sync

    pub fn sync_settings(&self) -> SyncSettings {
        let sync = self.sync.lock().expect("sync lock poisoned");
        SyncSettings {
            sync_enabled: sync.enabled,
            playback_device_id: sync.playback_device_id.clone(),
        }
    }

    pub fn sync_enabled(&self) -> bool {
        self.sync.lock().expect("sync lock poisoned").enabled
    }

    /// True when the desktop UI shows and controls local Soloist playback:
    /// unsynced, synced with this PC chosen, or no playback device chosen yet.
    pub fn local_playback_visible(&self) -> bool {
        let sync = self.sync.lock().expect("sync lock poisoned");
        if !sync.enabled {
            return true;
        }
        match sync.playback_device_id.as_deref() {
            None => true,
            Some(id) => self.local_device_id().as_deref() == Some(id),
        }
    }

    /// True when local Soloist state may be sent to the backend as the shared
    /// playback session. Off while unsynced or while the phone is chosen.
    pub fn should_publish_shared(&self) -> bool {
        if self.auth.lock().expect("auth lock poisoned").token.is_none() {
            return false;
        }
        self.sync_enabled() && self.local_playback_visible()
    }

    pub fn set_sync_controls(&self, app: &AppHandle, settings: &SyncSettings) {
        {
            let mut sync = self.sync.lock().expect("sync lock poisoned");
            sync.enabled = settings.sync_enabled;
            sync.playback_device_id = settings.playback_device_id.clone();
        }
        self.emit(app, "sync://settings", settings.clone());
    }

    /// Replace the snapshot shown in the UI and Windows media session.
    pub fn set_displayed_playback(&self, app: &AppHandle, snapshot: Option<PlaybackSnapshot>) {
        *self.playback.lock().expect("playback lock poisoned") = snapshot.clone();
        match snapshot.as_ref() {
            Some(snapshot) => crate::media_session::update(Some(snapshot)),
            None => crate::media_session::clear(),
        }
        self.emit(app, "playback://snapshot", snapshot);
    }

    pub fn reset_sync_state(&self) {
        *self.sync.lock().expect("sync lock poisoned") = SyncRuntime::default();
        *self.last_handoff.lock().expect("handoff lock poisoned") = None;
        *self
            .local_playback
            .lock()
            .expect("local playback lock poisoned") = None;
    }

    pub fn update_playback_remote(
        &self,
        app: &AppHandle,
        snapshot: PlaybackSnapshot,
        revision: u64,
    ) {
        let local_id = self.local_device_id();
        if let Some(local_id) = local_id.as_deref() {
            if snapshot.owner_device_id == local_id {
                // Never let an old snapshot of this device replace live Soloist
                // state. Backend normally does not echo, but stay defensive.
                return;
            }
        }
        {
            let sync = self.sync.lock().expect("sync lock poisoned");
            if !sync.enabled {
                // Unsynced: this PC shows only its own playback.
                return;
            }
            if let Some(chosen) = sync.playback_device_id.as_deref() {
                if local_id.as_deref() == Some(chosen) {
                    // This PC is the chosen playback device; Soloist is the source.
                    return;
                }
                if !snapshot.owner_device_id.is_empty() && snapshot.owner_device_id != chosen {
                    // Ignore stale snapshots from a device that is no longer chosen.
                    return;
                }
            }
        }
        {
            let mut ws = self.ws.lock().expect("ws lock poisoned");
            ws.revision = revision;
        }
        *self.playback.lock().expect("playback lock poisoned") = Some(snapshot.clone());
        crate::media_session::update(Some(&snapshot));
        self.emit(app, "playback://snapshot", snapshot);
    }

    /// Store a locally-owned snapshot, update the UI and media controls when
    /// this PC is the visible player, and send it to the backend when synced.
    pub fn publish_local_snapshot(&self, app: &AppHandle, snapshot: PlaybackSnapshot) {
        // Ignore Soloist events that arrive after sign-out so they cannot
        // repopulate the cleared snapshot or Windows media session.
        if self.auth.lock().expect("auth lock poisoned").token.is_none() {
            return;
        }
        *self
            .local_playback
            .lock()
            .expect("local playback lock poisoned") = Some(snapshot.clone());
        if self.local_playback_visible() {
            *self.playback.lock().expect("playback lock poisoned") = Some(snapshot.clone());
            crate::media_session::update(Some(&snapshot));
            self.emit(app, "playback://snapshot", snapshot.clone());
        }
        if self.should_publish_shared() {
            self.send_ws(ClientMessage::PlaybackState { snapshot });
        }
    }

    /// Predict the new state for a pause or resume command on locally-owned
    /// playback so the phone updates immediately while Soloist confirms.
    pub fn optimistic_command_snapshot(&self, command: &PlayerCommand) -> Option<PlaybackSnapshot> {
        let local_id = self.local_device_id()?;
        let current = self
            .playback
            .lock()
            .expect("playback lock poisoned")
            .clone()?;
        if current.owner_device_id != local_id || current.track.is_none() {
            return None;
        }
        let now = now_ms();
        let elapsed = ((now - current.position.timestamp_ms).max(0) as f64
            * current.position.speed.max(0.0))
            .round() as u64;
        let max_position = current.track.as_ref().map(|t| t.duration_ms).unwrap_or(0);
        let mut position = current.position.position_ms.saturating_add(elapsed);
        if max_position > 0 {
            position = position.min(max_position);
        }
        match command {
            PlayerCommand::Pause
                if matches!(
                    current.status,
                    PlaybackStatus::Playing | PlaybackStatus::Buffering
                ) =>
            {
                let mut next = current;
                next.status = PlaybackStatus::Paused;
                next.position = PositionAnchor {
                    position_ms: position,
                    timestamp_ms: now,
                    speed: 0.0,
                };
                Some(next)
            }
            PlayerCommand::Play { uri: None } if current.status != PlaybackStatus::Playing => {
                let mut next = current;
                if max_position > 0 && position >= max_position.saturating_sub(120) {
                    position = 0;
                }
                next.status = PlaybackStatus::Playing;
                next.position = PositionAnchor {
                    position_ms: position,
                    timestamp_ms: now,
                    speed: 1.0,
                };
                Some(next)
            }
            _ => None,
        }
    }

    /// Execute one command against the local Soloist process. Shared by the
    /// local command router and remote commands arriving from the phone.
    pub async fn execute_local_command(
        &self,
        command: &PlayerCommand,
    ) -> Result<(), crate::error::BridgeError> {
        let soloist = self.soloist.lock().await;
        let Some(handle) = soloist.handle.as_ref() else {
            let code = if soloist.status.state == SoloistState::NotConfigured {
                "soloist_not_configured"
            } else {
                "soloist_not_running"
            };
            let message = if code == "soloist_not_configured" {
                "Set up Soloist in Settings to play on this PC."
            } else {
                "Soloist is not running. Start it in Settings."
            };
            return Err(crate::error::BridgeError::new(code, message));
        };
        handle.send_player_command(command).map_err(|_| {
            crate::error::BridgeError::new("soloist_not_running", "Soloist is not connected.")
        })
    }
}

pub fn emit_event<T: Clone + Serialize>(app: &AppHandle, event: &str, payload: T) {
    if let Err(err) = app.emit(event, payload) {
        tracing::debug!(error = %err, event, "failed to emit UI event");
    }
}

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
