//! Synchronisation WebSocket hub (`/v1/ws`).
//!
//! One authenticated connection per device (a newer connection replaces an
//! older one). The hub keeps in-memory presence, tracks the last playback
//! owner per account and routes remote-control commands with acknowledgements.

use crate::auth::{access_token_is_valid, authenticate_access_token, bearer_token, AuthDevice};
use crate::db::{load_devices, now_ms};
use crate::error::AppError;
use crate::history::{sane_played_at, store_history_entry, validate_history_track};
use crate::state::AppState;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::Response;
use futures_util::stream::SplitSink;
use futures_util::{SinkExt, StreamExt};
use crate::tokens::with_spotify_token;
use harmonia_protocol::{
    ClientMessage, DeviceSummary, HarmoniaSettings, PlaybackSnapshot, PlaybackStatus,
    PlayerCommand, PositionAnchor, ServerMessage, SyncSettings, VisualizerFrame,
    MAX_WS_MESSAGE_BYTES, PROTOCOL_VERSION, VISUALIZER_BAND_COUNT, VISUALIZER_WAVE_COUNT,
};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const PENDING_TIMEOUT: Duration = Duration::from_secs(15);
const FLOOD_WINDOW: Duration = Duration::from_secs(10);
const FLOOD_LIMIT: u32 = 120;
const FRAME_WINDOW: Duration = Duration::from_secs(1);
const FRAME_LIMIT: usize = 45;

#[derive(Debug)]
struct ConnEntry {
    conn_id: String,
    tx: mpsc::UnboundedSender<ServerMessage>,
}

#[derive(Debug)]
struct PendingCommand {
    target_device: String,
    created_at: Instant,
}

#[derive(Debug, Default)]
struct HubState {
    conns: HashMap<String, HashMap<String, ConnEntry>>,
    owners: HashMap<String, String>,
    pending: HashMap<(String, String, String), PendingCommand>,
    /// account_id -> (device_id -> connection id that requested visuals).
    /// The connection id makes watcher state stale automatically when a device
    /// reconnects and replaces its old socket.
    watchers: HashMap<String, HashMap<String, String>>,
    /// Cached account sync controls for per-frame checks: (enabled, device).
    sync_controls: HashMap<String, (bool, Option<String>)>,
}

#[derive(Debug, Default)]
pub struct Hub {
    state: Mutex<HubState>,
}

fn watcher_active_locked(state: &HubState, account_id: &str) -> bool {
    let Some(watchers) = state.watchers.get(account_id) else {
        return false;
    };
    let Some(conns) = state.conns.get(account_id) else {
        return false;
    };
    watchers.iter().any(|(device_id, watcher_conn)| {
        conns
            .get(device_id)
            .is_some_and(|entry| entry.conn_id == *watcher_conn)
    })
}

struct FrameRateLimit {
    recent: VecDeque<Instant>,
}

impl FrameRateLimit {
    fn new() -> Self {
        Self {
            recent: VecDeque::with_capacity(FRAME_LIMIT),
        }
    }

    /// Sliding one-second window: true while fewer than 45 frames were
    /// accepted in the trailing second. Excess frames are dropped.
    fn allow(&mut self) -> bool {
        let now = Instant::now();
        while self
            .recent
            .front()
            .is_some_and(|then| now.duration_since(*then) >= FRAME_WINDOW)
        {
            self.recent.pop_front();
        }
        if self.recent.len() >= FRAME_LIMIT {
            return false;
        }
        self.recent.push_back(now);
        true
    }
}

impl Hub {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HubState> {
        match self.state.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /// Register a live connection. Returns `(conn_id, was_newly_online)`.
    pub fn register(
        &self,
        account_id: &str,
        device_id: &str,
        tx: mpsc::UnboundedSender<ServerMessage>,
    ) -> (String, bool) {
        let conn_id = crate::db::new_id();
        let mut state = self.lock();
        let account = state.conns.entry(account_id.to_string()).or_default();
        let was_offline = !account.contains_key(device_id);
        // Dropping the replaced sender closes the old connection task.
        account.insert(
            device_id.to_string(),
            ConnEntry {
                conn_id: conn_id.clone(),
                tx,
            },
        );
        (conn_id, was_offline)
    }

    /// Remove a connection only if it is still the current one for the device.
    /// Returns true when the device went offline.
    pub fn unregister(&self, account_id: &str, device_id: &str, conn_id: &str) -> bool {
        let mut state = self.lock();
        let mut offline = false;
        if let Some(account) = state.conns.get_mut(account_id) {
            let matches = account
                .get(device_id)
                .is_some_and(|entry| entry.conn_id == conn_id);
            if matches {
                account.remove(device_id);
                offline = true;
                if account.is_empty() {
                    state.conns.remove(account_id);
                }
            }
        }
        if offline {
            if state
                .owners
                .get(account_id)
                .is_some_and(|owner| owner == device_id)
            {
                state.owners.remove(account_id);
            }
            // Fail every pending command targeting the offline device.
            let keys: Vec<(String, String, String)> = state
                .pending
                .iter()
                .filter(|((account, _, _), pending)| {
                    account == account_id && pending.target_device == device_id
                })
                .map(|(key, _)| key.clone())
                .collect();
            for key in keys {
                if let Some(pending) = state.pending.remove(&key) {
                    let (account, requester, command_id) = key;
                    let _ = pending;
                    if let Some(tx) = state
                        .conns
                        .get(&account)
                        .and_then(|devices| devices.get(&requester))
                        .map(|entry| entry.tx.clone())
                    {
                        let _ = tx.send(ServerMessage::CommandAck {
                            command_id,
                            ok: false,
                            error: Some("target_offline".into()),
                        });
                    }
                }
            }
        }
        offline
    }

    /// Add/remove a live visualizer watcher for a connection. Returns the new
    /// aggregate watcher state when it changed, so the caller can broadcast it
    /// after releasing the hub lock.
    pub fn set_watcher(
        &self,
        account_id: &str,
        device_id: &str,
        conn_id: &str,
        active: bool,
    ) -> Option<bool> {
        let mut state = self.lock();
        let before = watcher_active_locked(&state, account_id);
        if active {
            state
                .watchers
                .entry(account_id.to_string())
                .or_default()
                .insert(device_id.to_string(), conn_id.to_string());
        } else {
            let mut empty = false;
            if let Some(watchers) = state.watchers.get_mut(account_id) {
                if watchers
                    .get(device_id)
                    .is_some_and(|stored| stored == conn_id)
                {
                    watchers.remove(device_id);
                }
                empty = watchers.is_empty();
            }
            if empty {
                state.watchers.remove(account_id);
            }
        }
        let after = watcher_active_locked(&state, account_id);
        (before != after).then_some(after)
    }

    /// Remove a watcher when its socket ends. Returns the new aggregate state
    /// when an entry owned by this connection was removed.
    pub fn remove_watcher(&self, account_id: &str, device_id: &str, conn_id: &str) -> Option<bool> {
        let mut state = self.lock();
        let mut removed = false;
        let mut empty = false;
        if let Some(watchers) = state.watchers.get_mut(account_id) {
            if watchers
                .get(device_id)
                .is_some_and(|stored| stored == conn_id)
            {
                watchers.remove(device_id);
                removed = true;
            }
            empty = watchers.is_empty();
        }
        if empty {
            state.watchers.remove(account_id);
        }
        if !removed {
            return None;
        }
        Some(watcher_active_locked(&state, account_id))
    }

    /// True when at least one live connection is watching visuals.
    pub fn watchers_active(&self, account_id: &str) -> bool {
        let state = self.lock();
        watcher_active_locked(&state, account_id)
    }

    /// Send a message only to live watcher connections of the account, except
    /// `exclude_device`. Returns true when at least one target existed.
    pub fn broadcast_to_watchers(
        &self,
        account_id: &str,
        exclude_device: Option<&str>,
        msg: ServerMessage,
    ) -> bool {
        let targets: Vec<mpsc::UnboundedSender<ServerMessage>> = {
            let state = self.lock();
            let mut targets = Vec::new();
            if let (Some(watchers), Some(conns)) =
                (state.watchers.get(account_id), state.conns.get(account_id))
            {
                for (device_id, watcher_conn) in watchers {
                    if exclude_device == Some(device_id.as_str()) {
                        continue;
                    }
                    if let Some(entry) = conns.get(device_id) {
                        if entry.conn_id == *watcher_conn {
                            targets.push(entry.tx.clone());
                        }
                    }
                }
            }
            targets
        };
        let had_targets = !targets.is_empty();
        for tx in targets {
            let _ = tx.send(msg.clone());
        }
        had_targets
    }

    /// Remove a device's connection (logout or revocation). Returns true when
    /// a connection existed.
    pub fn kick_device(&self, account_id: &str, device_id: &str) -> bool {
        let mut state = self.lock();
        let removed = state
            .conns
            .get_mut(account_id)
            .and_then(|account| account.remove(device_id))
            .is_some();
        if state
            .owners
            .get(account_id)
            .is_some_and(|owner| owner == device_id)
        {
            state.owners.remove(account_id);
        }
        let keys: Vec<(String, String, String)> = state
            .pending
            .iter()
            .filter(|((account, requester, _), pending)| {
                account == account_id
                    && (requester == device_id || pending.target_device == device_id)
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in keys {
            if let Some(pending) = state.pending.remove(&key) {
                let (account, requester, command_id) = key;
                if requester != device_id && pending.target_device == device_id {
                    if let Some(tx) = state
                        .conns
                        .get(&account)
                        .and_then(|devices| devices.get(&requester))
                        .map(|entry| entry.tx.clone())
                    {
                        let _ = tx.send(ServerMessage::CommandAck {
                            command_id,
                            ok: false,
                            error: Some("target_offline".into()),
                        });
                    }
                }
            }
        }
        removed
    }

    pub fn is_online(&self, account_id: &str, device_id: &str) -> bool {
        self.lock()
            .conns
            .get(account_id)
            .is_some_and(|devices| devices.contains_key(device_id))
    }

    pub fn online_count(&self, account_id: &str) -> usize {
        self.lock()
            .conns
            .get(account_id)
            .map(HashMap::len)
            .unwrap_or(0)
    }

    pub fn send_to(&self, account_id: &str, device_id: &str, msg: ServerMessage) -> bool {
        let tx = {
            let state = self.lock();
            state
                .conns
                .get(account_id)
                .and_then(|devices| devices.get(device_id))
                .map(|entry| entry.tx.clone())
        };
        match tx {
            Some(tx) => tx.send(msg).is_ok(),
            None => false,
        }
    }

    /// Broadcast to every connection of the account except `exclude_device`.
    pub fn broadcast(&self, account_id: &str, exclude_device: Option<&str>, msg: ServerMessage) {
        let targets: Vec<mpsc::UnboundedSender<ServerMessage>> = {
            let state = self.lock();
            state
                .conns
                .get(account_id)
                .map(|devices| {
                    devices
                        .iter()
                        .filter(|(device_id, _)| exclude_device != Some(device_id.as_str()))
                        .map(|(_, entry)| entry.tx.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        for tx in targets {
            let _ = tx.send(msg.clone());
        }
    }

    /// Expire pending commands older than the timeout and notify requesters.
    pub fn expire_pending(&self) {
        let mut state = self.lock();
        expire_pending_locked(&mut state);
    }

    pub fn set_owner(&self, account_id: &str, device_id: &str) {
        self.lock()
            .owners
            .insert(account_id.to_string(), device_id.to_string());
    }

    pub fn owner(&self, account_id: &str) -> Option<String> {
        self.lock().owners.get(account_id).cloned()
    }

    /// Cache the account's sync mode and chosen playback device for the
    /// per-message checks (visualiser frames arrive at 30 fps, so they must
    /// not query SQLite each time).
    pub fn set_sync_controls(&self, account_id: &str, enabled: bool, device: Option<String>) {
        self.lock()
            .sync_controls
            .insert(account_id.to_string(), (enabled, device));
    }

    pub fn sync_controls(&self, account_id: &str) -> (bool, Option<String>) {
        self.lock()
            .sync_controls
            .get(account_id)
            .cloned()
            .unwrap_or((true, None))
    }

    /// True if no pending command already uses this (account, requester, id).
    pub fn reserve_pending(
        &self,
        account_id: &str,
        requester_device: &str,
        command_id: &str,
        target_device: &str,
    ) -> bool {
        let mut state = self.lock();
        expire_pending_locked(&mut state);
        let key = (
            account_id.to_string(),
            requester_device.to_string(),
            command_id.to_string(),
        );
        if state.pending.contains_key(&key) {
            return false;
        }
        state.pending.insert(
            key,
            PendingCommand {
                target_device: target_device.to_string(),
                created_at: Instant::now(),
            },
        );
        true
    }

    pub fn cancel_pending(&self, account_id: &str, requester_device: &str, command_id: &str) {
        self.lock().pending.remove(&(
            account_id.to_string(),
            requester_device.to_string(),
            command_id.to_string(),
        ));
    }

    /// Complete a pending command sent by `target_device`. Returns the
    /// requester device id, if a matching pending command existed.
    pub fn take_pending_result(
        &self,
        account_id: &str,
        target_device: &str,
        command_id: &str,
    ) -> Option<String> {
        let mut state = self.lock();
        let key = state
            .pending
            .iter()
            .find(|((account, _, id), pending)| {
                account == account_id && id == command_id && pending.target_device == target_device
            })
            .map(|(key, _)| key.clone())?;
        state.pending.remove(&key).map(|_| key.1)
    }
}

fn expire_pending_locked(state: &mut HubState) {
    let now = Instant::now();
    let expired: Vec<(String, String, String)> = state
        .pending
        .iter()
        .filter(|(_, pending)| now.duration_since(pending.created_at) >= PENDING_TIMEOUT)
        .map(|(key, _)| key.clone())
        .collect();
    for key in expired {
        if state.pending.remove(&key).is_some() {
            let (account, requester, command_id) = key;
            if let Some(tx) = state
                .conns
                .get(&account)
                .and_then(|devices| devices.get(&requester))
                .map(|entry| entry.tx.clone())
            {
                let _ = tx.send(ServerMessage::CommandAck {
                    command_id,
                    ok: false,
                    error: Some("command_timeout".into()),
                });
            }
        }
    }
}

/// Broadcast `device_paired` (optional) + fresh `devices_changed` to an account.
pub async fn broadcast_devices_changed(
    state: &AppState,
    account_id: &str,
    paired: Option<DeviceSummary>,
) {
    let devices = match load_devices(state, account_id, None).await {
        Ok(devices) => devices,
        Err(err) => {
            tracing::warn!(error = %err, "could not load devices for broadcast");
            return;
        }
    };
    if let Some(device) = paired {
        state
            .hub()
            .broadcast(account_id, None, ServerMessage::DevicePaired { device });
    }
    state
        .hub()
        .broadcast(account_id, None, ServerMessage::DevicesChanged { devices });
}

// ---------------------------------------------------------------------------
// Sync state persistence
// ---------------------------------------------------------------------------

pub struct StoredSyncState {
    pub playback: Option<PlaybackSnapshot>,
    pub playback_revision: u64,
    pub settings: HarmoniaSettings,
    pub settings_updated_at: i64,
    pub sync_enabled: bool,
    pub playback_device_id: Option<String>,
}

impl Default for StoredSyncState {
    fn default() -> Self {
        Self {
            playback: None,
            playback_revision: 0,
            settings: HarmoniaSettings::default(),
            settings_updated_at: 0,
            sync_enabled: true,
            playback_device_id: None,
        }
    }
}

impl StoredSyncState {
    /// The device that currently plays the shared session while synced.
    pub fn effective_playback_device(&self) -> Option<String> {
        self.playback_device_id
            .clone()
            .filter(|id| !id.is_empty())
            .or_else(|| {
                self.playback
                    .as_ref()
                    .map(|snapshot| snapshot.owner_device_id.clone())
                    .filter(|id| !id.is_empty())
            })
    }

    pub fn sync_settings(&self) -> SyncSettings {
        SyncSettings {
            sync_enabled: self.sync_enabled,
            playback_device_id: self.playback_device_id.clone(),
        }
    }
}

pub fn sync_state_message(stored: StoredSyncState) -> ServerMessage {
    ServerMessage::SyncState {
        playback: stored.playback.map(Box::new),
        playback_revision: stored.playback_revision,
        settings: stored.settings,
        settings_updated_at: stored.settings_updated_at,
        sync_enabled: stored.sync_enabled,
        playback_device_id: stored.playback_device_id,
    }
}

pub async fn load_sync_state(
    state: &AppState,
    account_id: &str,
) -> Result<StoredSyncState, AppError> {
    let row = sqlx::query(
        "SELECT playback_json, playback_revision, settings_json, settings_updated_at, sync_enabled, playback_device_id FROM sync_state WHERE account_id = ?",
    )
    .bind(account_id)
    .fetch_optional(state.db())
    .await?;
    let Some(row) = row else {
        return Ok(StoredSyncState::default());
    };
    use sqlx::Row;
    let playback_json: Option<String> = row.get("playback_json");
    let playback = playback_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<PlaybackSnapshot>(raw).ok());
    let revision: i64 = row.get("playback_revision");
    let settings_json: Option<String> = row.get("settings_json");
    let settings = settings_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<HarmoniaSettings>(raw).ok())
        .unwrap_or_default()
        .sanitized();
    let settings_updated_at: i64 = row.get("settings_updated_at");
    let sync_enabled: i64 = row.try_get("sync_enabled").unwrap_or(1);
    let playback_device_id: Option<String> = row.try_get("playback_device_id").ok().flatten();
    Ok(StoredSyncState {
        playback,
        playback_revision: revision.max(0) as u64,
        settings,
        settings_updated_at,
        sync_enabled: sync_enabled != 0,
        playback_device_id: playback_device_id.filter(|id| !id.is_empty()),
    })
}

/// Broadcast the current sync_state to the account's connections.
pub async fn broadcast_sync_state(
    state: &AppState,
    account_id: &str,
    exclude_device: Option<&str>,
) -> Result<(), AppError> {
    let stored = load_sync_state(state, account_id).await?;
    state
        .hub()
        .broadcast(account_id, exclude_device, sync_state_message(stored));
    Ok(())
}

async fn ensure_sync_row(state: &AppState, account_id: &str) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO sync_state (account_id, playback_revision, settings_updated_at, sync_enabled) \
         VALUES (?, 0, 0, 1) ON CONFLICT(account_id) DO NOTHING",
    )
    .bind(account_id)
    .execute(state.db())
    .await?;
    Ok(())
}

async fn device_belongs_to_account(
    state: &AppState,
    account_id: &str,
    device_id: &str,
) -> Result<bool, AppError> {
    let found: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM devices WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
    )
    .bind(device_id)
    .bind(account_id)
    .fetch_optional(state.db())
    .await?;
    Ok(found.is_some())
}

/// Turn device sync on or off for the whole account. Both clients share this
/// mode: while off each device plays its own music independently.
pub async fn set_sync_mode(
    state: &AppState,
    account_id: &str,
    enabled: bool,
) -> Result<SyncSettings, AppError> {
    ensure_sync_row(state, account_id).await?;
    let current = load_sync_state(state, account_id).await?;
    let was_enabled = current.sync_enabled;
    let had_playback = current.playback.is_some();
    let mut chosen = current.playback_device_id.clone();
    if enabled && chosen.is_none() {
        if let Some(owner) = current.effective_playback_device() {
            if device_belongs_to_account(state, account_id, &owner).await? {
                chosen = Some(owner.clone());
            }
        }
    }
    sqlx::query("UPDATE sync_state SET sync_enabled = ?, playback_device_id = ? WHERE account_id = ?")
        .bind(if enabled { 1 } else { 0 })
        .bind(&chosen)
        .bind(account_id)
        .execute(state.db())
        .await?;
    state.hub().set_sync_controls(account_id, enabled, chosen.clone());
    if enabled {
        if let Some(device) = chosen.as_deref() {
            state.hub().set_owner(account_id, device);
        }
        // Re-enabling sync starts from a clean shared session: the chosen
        // device publishes its own playback (or stays idle). This prevents a
        // stale snapshot from before the unsynced period from reappearing.
        if !was_enabled && had_playback {
            publish_server_snapshot(state, account_id, PlaybackSnapshot::default(), None).await?;
        }
    }
    broadcast_sync_state(state, account_id, None).await?;
    Ok(SyncSettings {
        sync_enabled: enabled,
        playback_device_id: chosen,
    })
}

/// Choose which device plays the shared session while synced. Changing the
/// device clears the shared snapshot so the newly chosen device can publish
/// its own playback (and the old device pauses when it sees the change).
pub async fn set_sync_device(
    state: &AppState,
    account_id: &str,
    device_id: &str,
) -> Result<SyncSettings, AppError> {
    if !device_belongs_to_account(state, account_id, device_id).await? {
        return Err(AppError::not_found("That device is not signed in to this account."));
    }
    ensure_sync_row(state, account_id).await?;
    let current = load_sync_state(state, account_id).await?;
    let previous = current.effective_playback_device();
    sqlx::query("UPDATE sync_state SET playback_device_id = ? WHERE account_id = ?")
        .bind(device_id)
        .bind(account_id)
        .execute(state.db())
        .await?;
    state
        .hub()
        .set_sync_controls(account_id, current.sync_enabled, Some(device_id.to_string()));
    state.hub().set_owner(account_id, device_id);
    if previous.as_deref() != Some(device_id)
        && (previous.is_some() || current.playback.is_some())
    {
        publish_server_snapshot(state, account_id, PlaybackSnapshot::default(), None).await?;
    }
    broadcast_sync_state(state, account_id, None).await?;
    Ok(SyncSettings {
        sync_enabled: current.sync_enabled,
        playback_device_id: Some(device_id.to_string()),
    })
}

async fn persist_playback(
    state: &AppState,
    account_id: &str,
    snapshot: &mut PlaybackSnapshot,
) -> Result<u64, AppError> {
    // Allocate the revision first so the snapshot saved in playback_json
    // includes the same revision as the broadcast frame and sync_state.
    let mut tx = state.db().begin().await?;
    sqlx::query(
        "INSERT INTO sync_state (account_id, playback_revision, settings_updated_at) \
         VALUES (?, 0, 0) ON CONFLICT(account_id) DO NOTHING",
    )
    .bind(account_id)
    .execute(&mut *tx)
    .await?;
    let revision: i64 = sqlx::query_scalar(
        "UPDATE sync_state SET playback_revision = playback_revision + 1 \
         WHERE account_id = ? RETURNING playback_revision",
    )
    .bind(account_id)
    .fetch_one(&mut *tx)
    .await?;
    let revision = revision.max(0) as u64;
    snapshot.revision = revision;
    let json = serde_json::to_string(snapshot)?;
    sqlx::query("UPDATE sync_state SET playback_json = ? WHERE account_id = ?")
        .bind(&json)
        .bind(account_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(revision)
}

/// Persist `snapshot` (stamping its revision and `updated_at`) and send it to
/// the account's live devices except `exclude_device`.
pub(crate) async fn publish_server_snapshot(
    state: &AppState,
    account_id: &str,
    mut snapshot: PlaybackSnapshot,
    exclude_device: Option<&str>,
) -> Result<u64, AppError> {
    snapshot.updated_at = now_ms();
    let revision = persist_playback(state, account_id, &mut snapshot).await?;
    state.hub().broadcast(
        account_id,
        exclude_device,
        ServerMessage::PlaybackSnapshot {
            snapshot: Box::new(snapshot),
        },
    );
    Ok(revision)
}

/// Stop shared playback when a device signs out so music does not keep playing.
/// If another device owns playback we ask it to pause and save a paused snapshot
/// immediately; if the leaving device was the owner we clear shared playback.
/// A best-effort Spotify pause covers owners that are offline or slow to answer.
pub(crate) async fn stop_playback_after_device_leave(
    state: &AppState,
    account_id: &str,
    leaving_device_id: &str,
    leaving_device_name: &str,
) {
    let stored = match load_sync_state(state, account_id).await {
        Ok(stored) => stored,
        Err(_) => return,
    };
    let chosen_was_leaving = stored.playback_device_id.as_deref() == Some(leaving_device_id);
    let snapshot_owned_by_leaving = stored
        .playback
        .as_ref()
        .is_some_and(|snapshot| snapshot.owner_device_id == leaving_device_id);
    // While sync is off each device plays independently; signing out on one
    // device must not pause another device's music. The chosen playback device
    // is still dropped below so a revoked device can never stay selected.
    if stored.sync_enabled {
        let active = stored
            .playback
            .as_ref()
            .is_some_and(|snapshot| snapshot.track.is_some() && snapshot.status != PlaybackStatus::Idle);
        if active {
            let snapshot = stored.playback.clone().unwrap_or_default();
            let owner = stored
                .effective_playback_device()
                .unwrap_or_else(|| snapshot.owner_device_id.clone());
            let has_other_owner = !owner.is_empty() && owner != leaving_device_id;
            if has_other_owner && state.hub().is_online(account_id, &owner) {
                let _ = state.hub().send_to(
                    account_id,
                    &owner,
                    ServerMessage::PlaybackCommand {
                        command_id: uuid::Uuid::new_v4().to_string(),
                        from_device_id: leaving_device_id.to_string(),
                        from_device_name: leaving_device_name.to_string(),
                        command: PlayerCommand::Pause,
                    },
                );
            }
            if let Ok(integration) = state.spotify() {
                let api = integration.api.clone();
                let pause_state = state.clone();
                let account = account_id.to_string();
                tokio::spawn(async move {
                    let _ = tokio::time::timeout(Duration::from_secs(4), async move {
                        let _ = with_spotify_token(&pause_state, &account, |token| {
                            let api = api.clone();
                            async move { api.player_pause(&token, None).await }
                        })
                        .await;
                    })
                    .await;
                });
            }
            let next = if has_other_owner {
                let now = now_ms();
                let elapsed = ((now - snapshot.position.timestamp_ms).max(0) as f64
                    * snapshot.position.speed.max(0.0))
                    .round() as u64;
                let mut paused = snapshot.clone();
                let max_position = paused.track.as_ref().map(|t| t.duration_ms).unwrap_or(0);
                let mut position = paused.position.position_ms.saturating_add(elapsed);
                if max_position > 0 {
                    position = position.min(max_position);
                }
                paused.status = PlaybackStatus::Paused;
                paused.position = PositionAnchor {
                    position_ms: position,
                    timestamp_ms: now,
                    speed: 0.0,
                };
                paused
            } else {
                PlaybackSnapshot::default()
            };
            let _ = publish_server_snapshot(state, account_id, next, None).await;
        } else if snapshot_owned_by_leaving {
            // The stored snapshot is idle but still names the leaving device:
            // clear it so other devices do not show a dead playback owner.
            let _ = publish_server_snapshot(state, account_id, PlaybackSnapshot::default(), None).await;
        }
    }
    if chosen_was_leaving {
        let _ = sqlx::query(
            "UPDATE sync_state SET playback_device_id = NULL WHERE account_id = ? AND playback_device_id = ?",
        )
        .bind(account_id)
        .bind(leaving_device_id)
        .execute(state.db())
        .await;
        let updated = load_sync_state(state, account_id).await.ok();
        let enabled = updated
            .as_ref()
            .map(|s| s.sync_enabled)
            .unwrap_or(stored.sync_enabled);
        state.hub().set_sync_controls(account_id, enabled, None);
        let _ = broadcast_sync_state(state, account_id, None).await;
    }
}

async fn persist_settings(
    state: &AppState,
    account_id: &str,
    settings: &HarmoniaSettings,
    updated_at: i64,
) -> Result<(), AppError> {
    let json = serde_json::to_string(settings)?;
    sqlx::query(
        "INSERT INTO sync_state (account_id, settings_json, settings_updated_at) VALUES (?, ?, ?) \
         ON CONFLICT(account_id) DO UPDATE SET settings_json = excluded.settings_json, settings_updated_at = excluded.settings_updated_at",
    )
    .bind(account_id)
    .bind(&json)
    .bind(updated_at)
    .execute(state.db())
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Upgrade + socket loop
// ---------------------------------------------------------------------------

pub async fn ws_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    let token =
        bearer_token(&headers).ok_or_else(|| AppError::unauthorized("Sign in is required."))?;
    let auth = authenticate_access_token(&state, &token).await?;
    let ws = ws
        .max_message_size(MAX_WS_MESSAGE_BYTES)
        .max_frame_size(MAX_WS_MESSAGE_BYTES);
    Ok(ws.on_upgrade(move |socket| handle_socket(socket, state, auth)))
}

async fn close_with_code(sender: &mut SplitSink<WebSocket, Message>, code: u16, reason: &str) {
    let _ = sender
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.to_string().into(),
        })))
        .await;
}

fn flood_exceeded(window_start: &mut Instant, count: &mut u32) -> bool {
    if window_start.elapsed() >= FLOOD_WINDOW {
        *window_start = Instant::now();
        *count = 0;
    }
    *count += 1;
    *count > FLOOD_LIMIT
}

async fn send_direct(sender: &mut SplitSink<WebSocket, Message>, message: &ServerMessage) -> bool {
    match serde_json::to_string(message) {
        Ok(text) => sender.send(Message::Text(text.into())).await.is_ok(),
        Err(err) => {
            tracing::error!(error = %err, "failed to serialize server message");
            true
        }
    }
}

async fn handle_socket(socket: WebSocket, state: AppState, auth: AuthDevice) {
    let account_id = auth.account_id.clone();
    let device_id = auth.device_id.clone();
    let now = now_ms();
    db_touch_device(&state, &device_id, now).await;

    let (tx, mut out_rx) = mpsc::unbounded_channel::<ServerMessage>();
    let (conn_id, newly_online) = state.hub().register(&account_id, &device_id, tx.clone());

    // Initial snapshot sent to this device.
    let devices = match load_devices(&state, &account_id, Some(&device_id)).await {
        Ok(devices) => devices,
        Err(err) => {
            tracing::error!(error = %err, "ws hello devices failed");
            state.hub().unregister(&account_id, &device_id, &conn_id);
            return;
        }
    };
    let spotify = match state.db().acquire().await {
        Ok(mut conn) => crate::db::spotify_profile(&mut conn, &account_id)
            .await
            .ok()
            .flatten(),
        Err(_) => None,
    };
    let stored = load_sync_state(&state, &account_id).await.ok();
    if let Some(stored) = stored.as_ref() {
        state.hub().set_sync_controls(
            &account_id,
            stored.sync_enabled,
            stored.playback_device_id.clone(),
        );
    }
    let latest_revision = stored.as_ref().map(|s| s.playback_revision).unwrap_or(0);
    let current_device = devices
        .iter()
        .find(|device| device.id == device_id)
        .cloned()
        .unwrap_or(DeviceSummary {
            id: device_id.clone(),
            name: auth.device_name.clone(),
            platform: auth.platform,
            online: true,
            is_current: true,
            created_at: 0,
            last_seen_at: now,
        });
    let hello = ServerMessage::Hello {
        protocol_version: PROTOCOL_VERSION,
        server_time: now,
        account: auth.account.clone(),
        spotify,
        current_device,
        devices,
        latest_revision,
    };
    let sync_state = sync_state_message(stored.unwrap_or_default());
    let _ = tx.send(hello);
    let _ = tx.send(sync_state);
    if state.hub().watchers_active(&account_id) {
        let _ = tx.send(ServerMessage::VisualizerWatchState { active: true });
    }

    if newly_online {
        state.hub().broadcast(
            &account_id,
            Some(&device_id),
            ServerMessage::DeviceOnline {
                device_id: device_id.clone(),
                online: true,
            },
        );
    }
    // Drop this task's extra sender after the initial messages. The hub holds
    // the only remaining sender for this connection, so removing the hub entry
    // during revocation closes `out_rx` and ends the socket loop.
    drop(tx);

    let (mut sender, mut receiver) = socket.split();
    let mut flood_window_start = Instant::now();
    let mut flood_count: u32 = 0;
    let mut frame_limiter = FrameRateLimit::new();
    let mut sweep = tokio::time::interval(Duration::from_secs(1));
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = sweep.tick() => {
                state.hub().expire_pending();
                if !access_token_is_valid(&state, &auth).await {
                    close_with_code(&mut sender, 1008, "session_expired").await;
                    break;
                }
            }
            outbound = out_rx.recv() => {
                match outbound {
                    Some(message) => {
                        if !send_direct(&mut sender, &message).await {
                            break;
                        }
                    }
                    None => break,
                }
            }
            inbound = receiver.next() => {
                match inbound {
                    Some(Ok(Message::Text(text))) => {
                        if !access_token_is_valid(&state, &auth).await {
                            close_with_code(&mut sender, 1008, "session_revoked").await;
                            break;
                        }
                        let parsed: Result<ClientMessage, _> = serde_json::from_str(text.as_str());
                        let is_visualizer_frame =
                            matches!(parsed, Ok(ClientMessage::VisualizerFrame { .. }));
                        if is_visualizer_frame {
                            // Live visual frames have their own drop-only cap and
                            // never count toward the general message flood limit.
                            if !frame_limiter.allow() {
                                continue;
                            }
                        } else if flood_exceeded(&mut flood_window_start, &mut flood_count) {
                            let _ = send_direct(&mut sender, &ServerMessage::Error {
                                code: "rate_limited".into(),
                                message: "Too many messages. Reconnect after a short pause.".into(),
                            }).await;
                            close_with_code(&mut sender, 1008, "rate_limited").await;
                            break;
                        }
                        match parsed {
                            Err(_) => {
                                let _ = send_direct(&mut sender, &ServerMessage::Error {
                                    code: "bad_request".into(),
                                    message: "Message is not valid JSON for this protocol.".into(),
                                }).await;
                            }
                            Ok(message) => {
                                match process_client_message(&state, &auth, &conn_id, message).await {
                                    Ok((direct, close)) => {
                                        let mut failed = false;
                                        for reply in direct {
                                            if !send_direct(&mut sender, &reply).await {
                                                failed = true;
                                                break;
                                            }
                                        }
                                        if failed || close {
                                            break;
                                        }
                                    }
                                    Err(err) => {
                                        let reply = ServerMessage::Error {
                                            code: err.code,
                                            message: err.message,
                                        };
                                        if !send_direct(&mut sender, &reply).await {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Binary(_))) => {
                        if flood_exceeded(&mut flood_window_start, &mut flood_count) {
                            close_with_code(&mut sender, 1008, "rate_limited").await;
                            break;
                        }
                        let _ = send_direct(&mut sender, &ServerMessage::Error {
                            code: "bad_request".into(),
                            message: "Only JSON text messages are accepted.".into(),
                        })
                        .await;
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }

    let went_offline = state.hub().unregister(&account_id, &device_id, &conn_id);
    if went_offline {
        state.hub().broadcast(
            &account_id,
            None,
            ServerMessage::DeviceOnline {
                device_id: device_id.clone(),
                online: false,
            },
        );
    }
    if let Some(active) = state
        .hub()
        .remove_watcher(&account_id, &device_id, &conn_id)
    {
        state.hub().broadcast(
            &account_id,
            None,
            ServerMessage::VisualizerWatchState { active },
        );
    }
}

async fn db_touch_device(state: &AppState, device_id: &str, now: i64) {
    let _ = sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
        .bind(now)
        .bind(device_id)
        .execute(state.db())
        .await;
}

fn valid_command_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b.is_ascii_whitespace())
}

fn valid_visualizer_frame(frame: &VisualizerFrame) -> bool {
    if frame.bands.len() != VISUALIZER_BAND_COUNT
        || frame.waveform.len() != VISUALIZER_WAVE_COUNT
        || frame.sample_rate > 192_000
    {
        return false;
    }
    let unit = |value: f32| value.is_finite() && (0.0..=1.0).contains(&value);
    unit(frame.rms)
        && unit(frame.peak)
        && unit(frame.energy)
        && frame.bands.iter().all(|value| unit(*value))
        && frame
            .waveform
            .iter()
            .all(|value| value.is_finite() && (-1.0..=1.0).contains(value))
}

fn valid_playback_uri(uri: &str, allow_any_spotify: bool) -> bool {
    let trimmed = uri.trim();
    if trimmed != uri || trimmed.len() > 300 || trimmed.len() < 12 {
        return false;
    }
    if allow_any_spotify {
        trimmed.starts_with("spotify:")
    } else {
        trimmed.starts_with("spotify:track:")
    }
}

fn valid_play_uri(uri: &str) -> bool {
    if valid_playback_uri(uri, true) {
        return true;
    }
    for prefix in ["library:", "local:"] {
        if let Some(rest) = uri.strip_prefix(prefix) {
            return !rest.is_empty()
                && rest.len() <= 64
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        }
    }
    false
}

fn validate_command(command: &PlayerCommand) -> bool {
    match command {
        PlayerCommand::Play { uri } => uri.as_deref().map(valid_play_uri).unwrap_or(true),
        PlayerCommand::Seek { position_ms } => *position_ms <= 86_400_000,
        PlayerCommand::SetVolume { volume } => *volume <= 100,
        PlayerCommand::AddToQueue { uri } => valid_playback_uri(uri, false),
        PlayerCommand::Pause
        | PlayerCommand::Next
        | PlayerCommand::Previous
        | PlayerCommand::SetShuffle { .. }
        | PlayerCommand::SetRepeat { .. }
        | PlayerCommand::Activate
        | PlayerCommand::Deactivate => true,
    }
}

fn sanitize_snapshot(mut snapshot: PlaybackSnapshot) -> PlaybackSnapshot {
    // Bound the repeated lists so a single frame cannot bloat stored state.
    snapshot.queue.previous.truncate(100);
    snapshot.queue.upcoming.truncate(200);
    if let Some(track) = snapshot.track.as_mut() {
        if track.title.chars().count() > 300 {
            track.title = track.title.chars().take(300).collect();
        }
    }
    snapshot
}

/// Process one client message. Returns direct replies for the sender and a
/// flag asking the socket loop to close.
async fn process_client_message(
    state: &AppState,
    auth: &AuthDevice,
    conn_id: &str,
    message: ClientMessage,
) -> Result<(Vec<ServerMessage>, bool), AppError> {
    let account_id = auth.account_id.as_str();
    let device_id = auth.device_id.as_str();
    match message {
        ClientMessage::Ping { nonce } => Ok((vec![ServerMessage::Pong { nonce }], false)),
        ClientMessage::RequestSync => {
            let stored = load_sync_state(state, account_id).await?;
            Ok((vec![sync_state_message(stored)], false))
        }
        ClientMessage::PlaybackState { snapshot } => {
            let (sync_enabled, chosen_device) = state.hub().sync_controls(account_id);
            // While sync is off, devices play independently and their state
            // stays on the device. While synced, only the chosen playback
            // device may publish the shared session.
            if !sync_enabled {
                return Ok((Vec::new(), false));
            }
            if let Some(chosen) = chosen_device.as_deref() {
                if chosen != device_id {
                    return Ok((Vec::new(), false));
                }
            }
            let mut snapshot = sanitize_snapshot(snapshot);
            let now = now_ms();
            snapshot.owner_device_id = auth.device_id.clone();
            snapshot.owner_device_name = auth.device_name.clone();
            snapshot.updated_at = now;
            persist_playback(state, account_id, &mut snapshot).await?;
            let mut adopted_device = false;
            if chosen_device.is_none() {
                sqlx::query(
                    "UPDATE sync_state SET playback_device_id = ? WHERE account_id = ?",
                )
                .bind(device_id)
                .bind(account_id)
                .execute(state.db())
                .await?;
                state
                    .hub()
                    .set_sync_controls(account_id, true, Some(device_id.to_string()));
                adopted_device = true;
            }
            state.hub().set_owner(account_id, device_id);
            state.hub().broadcast(
                account_id,
                Some(device_id),
                ServerMessage::PlaybackSnapshot {
                    snapshot: Box::new(snapshot),
                },
            );
            let mut direct = Vec::new();
            if adopted_device {
                let _ = broadcast_sync_state(state, account_id, Some(device_id)).await;
            }
            // A phone may already be watching when playback moves to this
            // device; tell the new owner to start capturing/relaying.
            if state.hub().watchers_active(account_id) {
                direct.push(ServerMessage::VisualizerWatchState { active: true });
            }
            Ok((direct, false))
        }
        ClientMessage::RemoteCommand {
            target_device_id,
            command_id,
            command,
        } => {
            if !valid_command_id(&command_id) {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("bad_request".into()),
                    }],
                    false,
                ));
            }
            if !validate_command(&command) {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("invalid_command".into()),
                    }],
                    false,
                ));
            }
            let requested_target = target_device_id
                .as_deref()
                .map(str::trim)
                .filter(|target| !target.is_empty());
            if requested_target == Some(device_id) {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("bad_request".into()),
                    }],
                    false,
                ));
            }
            let stored = load_sync_state(state, account_id).await?;
            if !stored.sync_enabled {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("sync_disabled".into()),
                    }],
                    false,
                ));
            }
            let target = match requested_target {
                Some(target) => target.to_string(),
                None => match stored
                    .effective_playback_device()
                    .or_else(|| state.hub().owner(account_id))
                {
                    Some(owner) if owner != device_id => owner,
                    _ => {
                        return Ok((
                            vec![ServerMessage::CommandAck {
                                command_id,
                                ok: false,
                                error: Some("target_offline".into()),
                            }],
                            false,
                        ));
                    }
                },
            };
            if target == device_id {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("bad_request".into()),
                    }],
                    false,
                ));
            }
            // Validate that the target belongs to this account and is online.
            let target_exists: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM devices WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
            )
            .bind(&target)
            .bind(account_id)
            .fetch_optional(state.db())
            .await?;
            if target_exists.is_none() || !state.hub().is_online(account_id, &target) {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("target_offline".into()),
                    }],
                    false,
                ));
            }
            if !state
                .hub()
                .reserve_pending(account_id, device_id, &command_id, &target)
            {
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("bad_request".into()),
                    }],
                    false,
                ));
            }
            let forwarded = ServerMessage::PlaybackCommand {
                command_id: command_id.clone(),
                from_device_id: device_id.to_string(),
                from_device_name: auth.device_name.clone(),
                command,
            };
            if !state.hub().send_to(account_id, &target, forwarded) {
                state
                    .hub()
                    .cancel_pending(account_id, device_id, &command_id);
                return Ok((
                    vec![ServerMessage::CommandAck {
                        command_id,
                        ok: false,
                        error: Some("target_offline".into()),
                    }],
                    false,
                ));
            }
            Ok((Vec::new(), false))
        }
        ClientMessage::CommandResult {
            command_id,
            ok,
            error,
        } => {
            let Some(requester) =
                state
                    .hub()
                    .take_pending_result(account_id, device_id, &command_id)
            else {
                return Ok((Vec::new(), false));
            };
            let error = if ok {
                None
            } else {
                Some(match error {
                    Some(text) if !text.trim().is_empty() => {
                        text.chars().take(200).collect::<String>()
                    }
                    _ => "command_failed".to_string(),
                })
            };
            state.hub().send_to(
                account_id,
                &requester,
                ServerMessage::CommandAck {
                    command_id,
                    ok,
                    error,
                },
            );
            Ok((Vec::new(), false))
        }
        ClientMessage::SettingsUpdate { settings } => {
            let settings = settings.sanitized();
            let now = now_ms();
            persist_settings(state, account_id, &settings, now).await?;
            state.hub().broadcast(
                account_id,
                Some(device_id),
                ServerMessage::SettingsSnapshot {
                    settings,
                    updated_at: now,
                },
            );
            Ok((Vec::new(), false))
        }
        ClientMessage::HistoryAppend { entry } => {
            validate_history_track(&entry.track)?;
            let (id, played_at) = store_history_entry(
                state,
                account_id,
                device_id,
                &auth.device_name,
                &entry.track,
                sane_played_at(entry.played_at, now_ms()),
            )
            .await?;
            Ok((vec![ServerMessage::HistoryStored { id, played_at }], false))
        }
        ClientMessage::VisualizerWatch { active } => {
            let (sync_enabled, _) = state.hub().sync_controls(account_id);
            if active && !sync_enabled {
                return Ok((
                    vec![ServerMessage::VisualizerWatchState { active: false }],
                    false,
                ));
            }
            if let Some(active) = state
                .hub()
                .set_watcher(account_id, device_id, conn_id, active)
            {
                state.hub().broadcast(
                    account_id,
                    Some(device_id),
                    ServerMessage::VisualizerWatchState { active },
                );
            }
            Ok((Vec::new(), false))
        }
        ClientMessage::VisualizerFrame { frame } => {
            let (sync_enabled, chosen_device) = state.hub().sync_controls(account_id);
            if !sync_enabled {
                return Ok((Vec::new(), false));
            }
            if let Some(chosen) = chosen_device.as_deref() {
                if chosen != device_id {
                    return Ok((Vec::new(), false));
                }
            }
            if !valid_visualizer_frame(&frame) {
                return Ok((
                    vec![ServerMessage::Error {
                        code: "bad_request".into(),
                        message: "Invalid visualizer frame.".into(),
                    }],
                    false,
                ));
            }
            state.hub().broadcast_to_watchers(
                account_id,
                Some(device_id),
                ServerMessage::VisualizerFrame {
                    from_device_id: auth.device_id.clone(),
                    from_device_name: auth.device_name.clone(),
                    frame: Box::new(frame),
                    sent_at_ms: now_ms(),
                },
            );
            Ok((Vec::new(), false))
        }
    }
}
