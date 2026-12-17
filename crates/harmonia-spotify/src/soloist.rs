//! Spotify Soloist local WebSocket client.
//!
//! The official daemon exposes an opt-in, unauthenticated local WebSocket
//! (`soloist --ws 127.0.0.1:PORT`). Harmonia always binds it to loopback and
//! discovers the port from `ws.addr` / `ws.port` in the Soloist data directory.
//!
//! Public entry points:
//! - [`connect`] opens a connection and returns a [`SoloistHandle`] command
//!   sender plus a stream of [`SoloistEvent`] values.
//! - [`SoloistStateMapper`] folds Soloist's granular events into canonical
//!   [`PlaybackSnapshot`] values (including queue, position and options).
//! - [`SoloistCommand`] and [`SoloistCommand::from_player_command`] translate
//!   Harmonia's remote-control commands, including Soloist's two-switch repeat.

use crate::oauth::now_ms;
use futures_util::{SinkExt, StreamExt};
use harmonia_protocol::{
    AlbumRef, ArtistRef, ContextRef, PlaybackSnapshot, PlaybackSource, PlaybackStatus,
    PlayerCommand, PositionAnchor, QueueEntry, QueueSnapshot, RepeatMode, Track,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

#[derive(Debug, Error)]
pub enum SoloistError {
    #[error("Soloist WebSocket error: {0}")]
    WebSocket(String),
    #[error("Soloist connection is closed")]
    Closed,
    #[error("Soloist endpoint is not available yet in {0}")]
    EndpointMissing(String),
    #[error("invalid Soloist endpoint: {0}")]
    InvalidEndpoint(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entity {
    pub uri: String,
    pub entity_type: String,
    pub decorations: Decorations,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Decorations {
    pub identity: Option<Identity>,
    pub visual_identity: Option<VisualIdentity>,
    pub parent: Option<Parent>,
    pub creators: Vec<Creator>,
    pub playback: Option<DecorPlayback>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Identity {
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualIdentity {
    pub cover: Vec<Cover>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cover {
    pub url: String,
    pub size: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parent {
    pub entity: Option<Box<Entity>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Creator {
    pub entity: Option<Box<Entity>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DecorPlayback {
    pub duration_ms: u64,
    pub content_ratings: Vec<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackOptions {
    pub shuffle: bool,
    pub repeat: Option<String>,
    pub playback_speed: Option<f64>,
    pub modes: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueueEntity {
    pub uid: String,
    pub source: String,
    pub item: Option<Entity>,
}

/// Server-to-client Soloist events. Unknown event types are preserved as
/// [`SoloistEvent::Unknown`] so new Soloist builds never break the client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SoloistEvent {
    AuthState {
        #[serde(default)]
        logged_in: bool,
        #[serde(default)]
        is_active: bool,
        #[serde(default)]
        device_name: String,
    },
    PlaybackState {
        #[serde(default)]
        status: String,
        #[serde(default)]
        item: Option<Entity>,
        #[serde(default)]
        context: Option<Entity>,
        #[serde(default)]
        position: Option<PositionAnchor>,
        #[serde(default)]
        volume: Option<u8>,
        #[serde(default)]
        is_active: Option<bool>,
        #[serde(default)]
        options: Option<PlaybackOptions>,
        #[serde(default)]
        available_actions: Value,
    },
    TrackChanged {
        #[serde(default)]
        item: Option<Entity>,
    },
    PlaybackChanged {
        #[serde(default)]
        status: String,
    },
    VolumeChanged {
        #[serde(default)]
        volume: u8,
    },
    DeviceChanged {
        #[serde(default)]
        is_active: bool,
        #[serde(default)]
        device_name: Option<String>,
    },
    ContextChanged {
        #[serde(default)]
        context: Option<Entity>,
    },
    OptionsChanged {
        #[serde(default)]
        options: Option<PlaybackOptions>,
    },
    PositionSync {
        position: PositionAnchor,
    },
    QueueChanged {
        #[serde(default)]
        previous: Vec<QueueEntity>,
        #[serde(default)]
        upcoming: Vec<QueueEntity>,
    },
    CommandResult {
        #[serde(default)]
        command: Option<String>,
    },
    Error {
        #[serde(default)]
        message: String,
    },
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

/// Client-to-server Soloist commands. Serialize with [`SoloistCommand::to_wire`]
/// to add the required `"type": "command"` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum SoloistCommand {
    GetAuthState,
    GetState,
    GetQueue {
        #[serde(skip_serializing_if = "Option::is_none")]
        limit: Option<u32>,
    },
    Play {
        #[serde(skip_serializing_if = "Option::is_none")]
        uri: Option<String>,
    },
    Pause,
    SkipNext,
    SkipPrev,
    Seek {
        position_ms: u64,
    },
    SetVolume {
        volume: u8,
    },
    SetShuffle {
        enabled: bool,
    },
    SetRepeatContext {
        enabled: bool,
    },
    SetRepeatTrack {
        enabled: bool,
    },
    AddToQueue {
        uri: String,
    },
    Activate,
    Deactivate,
}

#[derive(Serialize)]
struct WireCommand<'a> {
    r#type: &'static str,
    #[serde(flatten)]
    command: &'a SoloistCommand,
}

impl SoloistCommand {
    /// Full JSON text frame, including `"type": "command"`.
    pub fn to_wire(&self) -> Value {
        serde_json::to_value(WireCommand {
            r#type: "command",
            command: self,
        })
        .expect("Soloist command is always serializable")
    }

    /// Soloist models repeat as two independent switches. Return the ordered
    /// pair of commands for repeat-off / context / track.
    pub fn repeat_commands(mode: RepeatMode) -> Vec<SoloistCommand> {
        match mode {
            RepeatMode::Off => vec![
                SoloistCommand::SetRepeatTrack { enabled: false },
                SoloistCommand::SetRepeatContext { enabled: false },
            ],
            RepeatMode::Context => vec![
                SoloistCommand::SetRepeatTrack { enabled: false },
                SoloistCommand::SetRepeatContext { enabled: true },
            ],
            RepeatMode::Track => vec![
                SoloistCommand::SetRepeatContext { enabled: false },
                SoloistCommand::SetRepeatTrack { enabled: true },
            ],
        }
    }

    /// Translate a canonical Harmonia [`PlayerCommand`] into one or more
    /// Soloist commands (repeat expands to two frames).
    pub fn from_player_command(command: &PlayerCommand) -> Vec<SoloistCommand> {
        match command {
            PlayerCommand::Play { uri } => vec![SoloistCommand::Play { uri: uri.clone() }],
            PlayerCommand::Pause => vec![SoloistCommand::Pause],
            PlayerCommand::Next => vec![SoloistCommand::SkipNext],
            PlayerCommand::Previous => vec![SoloistCommand::SkipPrev],
            PlayerCommand::Seek { position_ms } => vec![SoloistCommand::Seek {
                position_ms: *position_ms,
            }],
            PlayerCommand::SetVolume { volume } => vec![SoloistCommand::SetVolume {
                volume: (*volume).min(100),
            }],
            PlayerCommand::SetShuffle { enabled } => {
                vec![SoloistCommand::SetShuffle { enabled: *enabled }]
            }
            PlayerCommand::SetRepeat { mode } => Self::repeat_commands(*mode),
            PlayerCommand::AddToQueue { uri } => {
                vec![SoloistCommand::AddToQueue { uri: uri.clone() }]
            }
            PlayerCommand::Activate => vec![SoloistCommand::Activate],
            PlayerCommand::Deactivate => vec![SoloistCommand::Deactivate],
        }
    }
}

// ---------------------------------------------------------------------------
// Connection
// ---------------------------------------------------------------------------

/// Cheap cloneable command sender for an open Soloist connection.
#[derive(Debug, Clone)]
pub struct SoloistHandle {
    tx: mpsc::UnboundedSender<String>,
}

impl SoloistHandle {
    pub fn send(&self, command: &SoloistCommand) -> Result<(), SoloistError> {
        self.tx
            .send(command.to_wire().to_string())
            .map_err(|_| SoloistError::Closed)
    }

    pub fn send_player_command(&self, command: &PlayerCommand) -> Result<(), SoloistError> {
        for frame in SoloistCommand::from_player_command(command) {
            self.send(&frame)?;
        }
        Ok(())
    }

    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

/// Connect to a Soloist local WebSocket endpoint.
///
/// Returns a command handle and a receiver of parsed events. A background task
/// owns the socket; dropping all [`SoloistHandle`] clones closes it. The task
/// ends when the socket closes, at which point the event receiver drains and
/// returns `None`.
pub async fn connect(
    ws_url: &str,
) -> Result<(SoloistHandle, mpsc::UnboundedReceiver<SoloistEvent>), SoloistError> {
    let (stream, _) = tokio_tungstenite::connect_async(ws_url)
        .await
        .map_err(|e| SoloistError::WebSocket(e.to_string()))?;
    let (mut write, mut read) = stream.split();
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<String>();
    let (evt_tx, evt_rx) = mpsc::unbounded_channel::<SoloistEvent>();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                outbound = cmd_rx.recv() => {
                    match outbound {
                        Some(text) => {
                            if write.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                        None => {
                            let _ = write.close().await;
                            break;
                        }
                    }
                }
                inbound = read.next() => {
                    match inbound {
                        Some(Ok(Message::Text(text))) => {
                            match serde_json::from_str::<SoloistEvent>(text.as_str()) {
                                Ok(event) => {
                                    if evt_tx.send(event).is_err() {
                                        break;
                                    }
                                }
                                Err(err) => tracing::warn!(error = %err, "ignoring malformed Soloist frame"),
                            }
                        }
                        Some(Ok(Message::Close(_))) | None => break,
                        Some(Ok(_)) => {}
                        Some(Err(err)) => {
                            tracing::debug!(error = %err, "Soloist WebSocket read ended");
                            break;
                        }
                    }
                }
            }
        }
    });

    Ok((SoloistHandle { tx: cmd_tx }, evt_rx))
}

/// Read `ws.addr` and `ws.port` from the Soloist data directory and build the
/// local WebSocket URL.
pub fn discover_ws_endpoint(data_dir: &Path) -> Result<String, SoloistError> {
    let addr_path = data_dir.join("ws.addr");
    let port_path = data_dir.join("ws.port");
    let addr = std::fs::read_to_string(&addr_path)
        .map_err(|_| SoloistError::EndpointMissing(addr_path.display().to_string()))?
        .trim()
        .to_string();
    let port_raw = std::fs::read_to_string(&port_path)
        .map_err(|_| SoloistError::EndpointMissing(port_path.display().to_string()))?
        .trim()
        .to_string();
    let port: u16 = port_raw
        .parse()
        .map_err(|_| SoloistError::InvalidEndpoint(format!("invalid ws.port: {port_raw:?}")))?;
    if addr.is_empty() {
        return Err(SoloistError::InvalidEndpoint("empty ws.addr".into()));
    }
    if port == 0 {
        return Err(SoloistError::InvalidEndpoint("invalid ws.port: 0".into()));
    }
    // Soloist exposes an unauthenticated loopback control socket. Refuse any
    // address that would send playback commands off this machine.
    let bare = addr.trim_start_matches('[').trim_end_matches(']');
    let is_loopback = bare.eq_ignore_ascii_case("localhost")
        || bare
            .parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false);
    if !is_loopback {
        return Err(SoloistError::InvalidEndpoint(format!(
            "non-loopback ws.addr: {addr:?}"
        )));
    }
    let host = if addr.contains(':') && !addr.starts_with('[') {
        format!("[{addr}]")
    } else {
        addr
    };
    Ok(format!("ws://{host}:{port}"))
}

/// Poll for Soloist runtime files until they appear or `timeout` elapses.
pub async fn wait_for_ws_endpoint(
    data_dir: &Path,
    timeout: Duration,
) -> Result<String, SoloistError> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        match discover_ws_endpoint(data_dir) {
            Ok(endpoint) => return Ok(endpoint),
            Err(err) => {
                if tokio::time::Instant::now() >= deadline {
                    return Err(err);
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Event folding and canonical mapping
// ---------------------------------------------------------------------------

pub fn status_from_str(value: &str) -> PlaybackStatus {
    match value.trim().to_ascii_lowercase().as_str() {
        "playing" => PlaybackStatus::Playing,
        "paused" => PlaybackStatus::Paused,
        "buffering" => PlaybackStatus::Buffering,
        _ => PlaybackStatus::Idle,
    }
}

pub fn repeat_from_str(value: &str) -> RepeatMode {
    match value.trim().to_ascii_lowercase().as_str() {
        "context" => RepeatMode::Context,
        "track" => RepeatMode::Track,
        _ => RepeatMode::Off,
    }
}

fn best_cover(list: &[Cover]) -> Option<String> {
    let rank = |size: &str| match size {
        "xlarge" => 4,
        "large" => 3,
        "default" => 2,
        "small" => 1,
        _ => 0,
    };
    list.iter()
        .filter(|c| !c.url.is_empty())
        .max_by_key(|c| rank(&c.size))
        .map(|c| c.url.clone())
}

fn entity_cover(entity: &Entity) -> Option<String> {
    entity
        .decorations
        .visual_identity
        .as_ref()
        .and_then(|v| best_cover(&v.cover))
}

fn nested_cover(entity: &Entity) -> Option<String> {
    entity_cover(entity).or_else(|| {
        entity
            .decorations
            .parent
            .as_ref()
            .and_then(|p| p.entity.as_deref())
            .and_then(entity_cover)
    })
}

fn uri_tail(uri: &str) -> String {
    uri.rsplit(':').next().unwrap_or(uri).to_string()
}

/// Convert a Soloist entity (track, episode, etc.) into Harmonia's canonical
/// track shape. Returns `None` for entities with no URI.
pub fn entity_to_track(entity: &Entity) -> Option<Track> {
    if entity.uri.trim().is_empty() {
        return None;
    }
    let title = entity
        .decorations
        .identity
        .as_ref()
        .map(|i| i.name.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Untitled".into());

    let mut artists: Vec<ArtistRef> = entity
        .decorations
        .creators
        .iter()
        .filter_map(|c| c.entity.as_ref())
        .filter(|e| !e.uri.is_empty())
        .map(|e| ArtistRef {
            id: uri_tail(&e.uri),
            name: e
                .decorations
                .identity
                .as_ref()
                .map(|i| i.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Unknown artist".into()),
        })
        .collect();

    let parent = entity
        .decorations
        .parent
        .as_ref()
        .and_then(|p| p.entity.as_deref());
    let parent_cover = parent.and_then(entity_cover);
    let own_cover = entity_cover(entity);
    let cover_url = parent_cover.clone().or(own_cover);

    if artists.is_empty() {
        if let Some(parent_entity) = parent {
            let name = parent_entity
                .decorations
                .identity
                .as_ref()
                .map(|i| i.name.clone())
                .filter(|s| !s.is_empty());
            if let Some(name) = name {
                artists.push(ArtistRef {
                    id: uri_tail(&parent_entity.uri),
                    name,
                });
            }
        }
    }

    let album = parent
        .map(|p| AlbumRef {
            id: uri_tail(&p.uri),
            name: p
                .decorations
                .identity
                .as_ref()
                .map(|i| i.name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Spotify".into()),
            cover_url: parent_cover.clone(),
        })
        .unwrap_or_else(|| AlbumRef {
            id: String::new(),
            name: "Spotify".into(),
            cover_url: cover_url.clone(),
        });

    let playback = entity.decorations.playback.as_ref();
    let duration_ms = playback.map(|p| p.duration_ms).unwrap_or(0);
    let explicit = playback.is_some_and(|p| {
        p.content_ratings.iter().any(|rating| {
            rating
                .as_str()
                .or_else(|| rating.get("label").and_then(Value::as_str))
                .is_some_and(|s| s.eq_ignore_ascii_case("explicit"))
        })
    });

    Some(Track {
        id: uri_tail(&entity.uri),
        uri: entity.uri.clone(),
        title,
        artists,
        album,
        cover_url,
        duration_ms,
        explicit,
        preview_url: None,
        is_playable: None,
    })
}

/// Convert a Soloist context entity (playlist, album, artist) to canonical.
pub fn entity_to_context(entity: &Entity) -> Option<ContextRef> {
    if entity.uri.trim().is_empty() {
        return None;
    }
    Some(ContextRef {
        uri: entity.uri.clone(),
        kind: entity.entity_type.clone(),
        title: entity
            .decorations
            .identity
            .as_ref()
            .map(|i| i.name.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Spotify".into()),
        cover_url: nested_cover(entity),
    })
}

fn queue_entries(list: &[QueueEntity]) -> Vec<QueueEntry> {
    list.iter()
        .filter_map(|entry| {
            let entity = entry.item.as_ref()?;
            let track = entity_to_track(entity)?;
            Some(QueueEntry {
                uid: if entry.uid.is_empty() {
                    track.uri.clone()
                } else {
                    entry.uid.clone()
                },
                source: if entry.source.is_empty() {
                    "context".into()
                } else {
                    entry.source.clone()
                },
                track,
            })
        })
        .collect()
}

/// Folds Soloist's granular events into a canonical [`PlaybackSnapshot`].
///
/// The mapper keeps the last snapshot and returns a clone whenever an event
/// changes it. `owner_device_id` is left empty; the host stamps its device id
/// when publishing to the backend.
#[derive(Debug, Clone)]
pub struct SoloistStateMapper {
    device_name: String,
    snapshot: Option<PlaybackSnapshot>,
}

impl SoloistStateMapper {
    pub fn new(device_name: impl Into<String>) -> Self {
        Self {
            device_name: device_name.into(),
            snapshot: None,
        }
    }

    pub fn set_device_name(&mut self, name: impl Into<String>) {
        self.device_name = name.into();
    }

    pub fn snapshot(&self) -> Option<&PlaybackSnapshot> {
        self.snapshot.as_ref()
    }

    fn ensure_snapshot(&mut self) -> &mut PlaybackSnapshot {
        let name = self.device_name.clone();
        self.snapshot.get_or_insert_with(|| {
            let now = now_ms();
            PlaybackSnapshot {
                owner_device_name: name,
                source: PlaybackSource::Soloist,
                status: PlaybackStatus::Idle,
                position: PositionAnchor {
                    position_ms: 0,
                    timestamp_ms: now,
                    speed: 0.0,
                },
                ..Default::default()
            }
        })
    }

    fn advance_position(snapshot: &mut PlaybackSnapshot, now: i64) {
        let elapsed = now.saturating_sub(snapshot.position.timestamp_ms).max(0) as f64;
        let speed = if snapshot.position.speed.is_finite() {
            snapshot.position.speed.clamp(0.0, 4.0)
        } else {
            0.0
        };
        let position = snapshot.position.position_ms as f64 + elapsed * speed;
        let duration = snapshot.track.as_ref().map(|t| t.duration_ms).unwrap_or(0);
        let mut pos = position.max(0.0).round() as u64;
        if duration > 0 {
            pos = pos.min(duration);
        }
        snapshot.position.position_ms = pos;
        snapshot.position.timestamp_ms = now;
    }

    /// Apply one Soloist event. Returns the updated snapshot when state changed.
    pub fn apply_event(&mut self, event: &SoloistEvent) -> Option<PlaybackSnapshot> {
        let now = now_ms();
        match event {
            SoloistEvent::AuthState { device_name, .. } => {
                if !device_name.trim().is_empty() {
                    self.device_name = device_name.trim().to_string();
                    if let Some(snapshot) = self.snapshot.as_mut() {
                        snapshot.owner_device_name = self.device_name.clone();
                    }
                }
                None
            }
            SoloistEvent::PlaybackState {
                status,
                item,
                context,
                position,
                volume,
                options,
                ..
            } => {
                let name = self.device_name.clone();
                let status = status_from_str(status);
                let track = item.as_ref().and_then(entity_to_track);
                let context = context.as_ref().and_then(entity_to_context);
                let mut pos = position.unwrap_or(PositionAnchor {
                    position_ms: 0,
                    timestamp_ms: now,
                    speed: if status == PlaybackStatus::Playing {
                        1.0
                    } else {
                        0.0
                    },
                });
                if pos.timestamp_ms <= 0 {
                    pos.timestamp_ms = now;
                }
                let prev = self.snapshot.take();
                let queue = prev.map(|p| p.queue).unwrap_or_default();
                let shuffle = options.as_ref().map(|o| o.shuffle).unwrap_or(false);
                let repeat = options
                    .as_ref()
                    .and_then(|o| o.repeat.as_deref())
                    .map(repeat_from_str)
                    .unwrap_or(RepeatMode::Off);
                let snapshot = PlaybackSnapshot {
                    owner_device_id: String::new(),
                    owner_device_name: name,
                    source: PlaybackSource::Soloist,
                    status,
                    track,
                    context,
                    position: pos,
                    volume: volume.map(|v| v.min(100)),
                    shuffle,
                    repeat,
                    queue,
                    updated_at: now,
                    revision: 0,
                };
                self.snapshot = Some(snapshot.clone());
                Some(snapshot)
            }
            SoloistEvent::TrackChanged { item } => {
                let snapshot = self.ensure_snapshot();
                snapshot.source = PlaybackSource::Soloist;
                snapshot.track = item.as_ref().and_then(entity_to_track);
                snapshot.position = PositionAnchor {
                    position_ms: 0,
                    timestamp_ms: now,
                    speed: if snapshot.status == PlaybackStatus::Playing {
                        1.0
                    } else {
                        0.0
                    },
                };
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::PlaybackChanged { status } => {
                let snapshot = self.ensure_snapshot();
                Self::advance_position(snapshot, now);
                snapshot.status = status_from_str(status);
                snapshot.position.speed = if snapshot.status == PlaybackStatus::Playing {
                    1.0
                } else {
                    0.0
                };
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::VolumeChanged { volume } => {
                let snapshot = self.ensure_snapshot();
                snapshot.volume = Some((*volume).min(100));
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::DeviceChanged { device_name, .. } => {
                if let Some(name) = device_name.as_ref().filter(|n| !n.trim().is_empty()) {
                    self.device_name = name.trim().to_string();
                    let clean_name = self.device_name.clone();
                    let snapshot = self.ensure_snapshot();
                    snapshot.owner_device_name = clean_name;
                    snapshot.updated_at = now;
                    return self.snapshot.clone();
                }
                None
            }
            SoloistEvent::ContextChanged { context } => {
                let snapshot = self.ensure_snapshot();
                snapshot.context = context.as_ref().and_then(entity_to_context);
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::OptionsChanged { options } => {
                let options = options.as_ref()?;
                let snapshot = self.ensure_snapshot();
                snapshot.shuffle = options.shuffle;
                if let Some(repeat) = options.repeat.as_deref() {
                    snapshot.repeat = repeat_from_str(repeat);
                }
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::PositionSync { position } => {
                let snapshot = self.ensure_snapshot();
                snapshot.position = *position;
                if snapshot.position.timestamp_ms <= 0 {
                    snapshot.position.timestamp_ms = now;
                }
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::QueueChanged { previous, upcoming } => {
                let snapshot = self.ensure_snapshot();
                snapshot.queue = QueueSnapshot {
                    previous: queue_entries(previous),
                    upcoming: queue_entries(upcoming),
                };
                snapshot.updated_at = now;
                self.snapshot.clone()
            }
            SoloistEvent::CommandResult { .. }
            | SoloistEvent::Error { .. }
            | SoloistEvent::Unknown => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn command_wire_shapes() {
        let cmd = SoloistCommand::SetVolume { volume: 42 };
        assert_eq!(
            cmd.to_wire(),
            json!({"type": "command", "command": "set_volume", "volume": 42})
        );
        let play = SoloistCommand::Play { uri: None };
        assert_eq!(
            play.to_wire(),
            json!({"type": "command", "command": "play"})
        );
        let q = SoloistCommand::GetQueue { limit: Some(10) };
        assert_eq!(
            q.to_wire(),
            json!({"type": "command", "command": "get_queue", "limit": 10})
        );
    }

    #[test]
    fn repeat_maps_to_two_switches_in_order() {
        assert_eq!(
            SoloistCommand::repeat_commands(RepeatMode::Context),
            vec![
                SoloistCommand::SetRepeatTrack { enabled: false },
                SoloistCommand::SetRepeatContext { enabled: true },
            ]
        );
        assert_eq!(
            SoloistCommand::repeat_commands(RepeatMode::Off),
            vec![
                SoloistCommand::SetRepeatTrack { enabled: false },
                SoloistCommand::SetRepeatContext { enabled: false },
            ]
        );
        assert_eq!(
            SoloistCommand::from_player_command(&PlayerCommand::SetRepeat {
                mode: RepeatMode::Track
            }),
            vec![
                SoloistCommand::SetRepeatContext { enabled: false },
                SoloistCommand::SetRepeatTrack { enabled: true },
            ]
        );
    }

    #[test]
    fn maps_all_player_commands() {
        assert_eq!(
            SoloistCommand::from_player_command(&PlayerCommand::AddToQueue {
                uri: "spotify:track:t1".into()
            }),
            vec![SoloistCommand::AddToQueue {
                uri: "spotify:track:t1".into()
            }]
        );
        assert_eq!(
            SoloistCommand::from_player_command(&PlayerCommand::Previous),
            vec![SoloistCommand::SkipPrev]
        );
        let play = SoloistCommand::from_player_command(&PlayerCommand::Play {
            uri: Some("spotify:playlist:p1".into()),
        });
        assert_eq!(
            play[0].to_wire(),
            json!({"type": "command", "command": "play", "uri": "spotify:playlist:p1"})
        );
    }

    fn sample_state_json() -> Value {
        json!({
            "type": "playback_state",
            "status": "playing",
            "item": {
                "uri": "spotify:track:t1",
                "entity_type": "track",
                "decorations": {
                    "identity": {"name": "Tide Line"},
                    "visual_identity": {"cover": [
                        {"url": "https://img/small.jpg", "size": "small"},
                        {"url": "https://img/large.jpg", "size": "large"}
                    ]},
                    "parent": {"entity": {
                        "uri": "spotify:album:a1", "entity_type": "album",
                        "decorations": {"identity": {"name": "Harbour Lights"}}
                    }},
                    "creators": [{"entity": {
                        "uri": "spotify:artist:ar1", "entity_type": "artist",
                        "decorations": {"identity": {"name": "Aster"}}
                    }}],
                    "playback": {"duration_ms": 210000, "content_ratings": ["explicit"]}
                }
            },
            "context": {
                "uri": "spotify:playlist:p1", "entity_type": "playlist",
                "decorations": {"identity": {"name": "Night Drive"}}
            },
            "position": {"position_ms": 45000, "timestamp_ms": 1747654321000i64, "speed": 1.0},
            "volume": 65,
            "is_active": true,
            "options": {"shuffle": true, "repeat": "context", "playback_speed": 1.0, "modes": {}}
        })
    }

    #[test]
    fn parses_and_maps_playback_state() {
        let event: SoloistEvent = serde_json::from_value(sample_state_json()).unwrap();
        let mut mapper = SoloistStateMapper::new("Studio PC");
        let snapshot = mapper.apply_event(&event).unwrap();
        assert_eq!(snapshot.status, PlaybackStatus::Playing);
        assert_eq!(snapshot.volume, Some(65));
        assert!(snapshot.shuffle);
        assert_eq!(snapshot.repeat, RepeatMode::Context);
        let track = snapshot.track.unwrap();
        assert_eq!(track.title, "Tide Line");
        assert_eq!(track.artist_line(), "Aster");
        assert_eq!(track.cover_url.as_deref(), Some("https://img/large.jpg"));
        assert_eq!(track.album.name, "Harbour Lights");
        assert_eq!(track.duration_ms, 210000);
        assert!(track.explicit);
        assert_eq!(snapshot.context.unwrap().title, "Night Drive");
        assert_eq!(snapshot.owner_device_name, "Studio PC");
        assert_eq!(snapshot.position.position_ms, 45000);
    }

    #[test]
    fn granular_events_update_snapshot() {
        let mut mapper = SoloistStateMapper::new("Kitchen");
        let event: SoloistEvent = serde_json::from_value(sample_state_json()).unwrap();
        mapper.apply_event(&event);

        let queue: SoloistEvent = serde_json::from_value(json!({
            "type": "queue_changed",
            "previous": [],
            "upcoming": [
                {"uid": "q1", "source": "queue", "item": {
                    "uri": "spotify:track:t2", "entity_type": "track",
                    "decorations": {"identity": {"name": "Next Song"}}
                }},
                {"uid": "null-item", "source": "context", "item": null}
            ]
        }))
        .unwrap();
        let snapshot = mapper.apply_event(&queue).unwrap();
        assert_eq!(snapshot.queue.upcoming.len(), 1);
        assert_eq!(snapshot.queue.upcoming[0].uid, "q1");
        assert_eq!(snapshot.queue.upcoming[0].track.title, "Next Song");

        let pause: SoloistEvent =
            serde_json::from_value(json!({"type": "playback_changed", "status": "paused"}))
                .unwrap();
        let snapshot = mapper.apply_event(&pause).unwrap();
        assert_eq!(snapshot.status, PlaybackStatus::Paused);
        assert_eq!(snapshot.position.speed, 0.0);

        let vol: SoloistEvent =
            serde_json::from_value(json!({"type": "volume_changed", "volume": 42})).unwrap();
        assert_eq!(mapper.apply_event(&vol).unwrap().volume, Some(42));

        let opts: SoloistEvent = serde_json::from_value(json!({"type": "options_changed", "options": {"shuffle": false, "repeat": "track", "playback_speed": 1.0, "modes": {}}})).unwrap();
        let snapshot = mapper.apply_event(&opts).unwrap();
        assert!(!snapshot.shuffle);
        assert_eq!(snapshot.repeat, RepeatMode::Track);
    }

    #[test]
    fn unknown_events_do_not_break_parsing() {
        let event: SoloistEvent =
            serde_json::from_value(json!({"type": "future_event", "x": 1})).unwrap();
        assert_eq!(event, SoloistEvent::Unknown);
        let err: SoloistEvent = serde_json::from_value(
            json!({"type": "error", "message": "command requires authentication"}),
        )
        .unwrap();
        assert!(matches!(err, SoloistEvent::Error { .. }));
    }

    #[tokio::test]
    async fn connects_to_local_websocket_and_exchanges_frames() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            let (mut write, mut read) = ws.split();
            let hello = json!({"type": "auth_state", "logged_in": true, "is_active": false, "device_name": "Test"});
            write
                .send(Message::Text(hello.to_string().into()))
                .await
                .unwrap();
            let msg = read.next().await.unwrap().unwrap();
            let received: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
            assert_eq!(received["command"], "pause");
            let state = sample_state_json();
            write
                .send(Message::Text(state.to_string().into()))
                .await
                .unwrap();
        });

        let (handle, mut events) = connect(&format!("ws://{addr}")).await.unwrap();
        let first = events.recv().await.unwrap();
        assert!(matches!(
            first,
            SoloistEvent::AuthState {
                logged_in: true,
                ..
            }
        ));
        handle.send(&SoloistCommand::Pause).unwrap();
        let second = events.recv().await.unwrap();
        assert!(matches!(second, SoloistEvent::PlaybackState { .. }));
        drop(handle);
        server.await.unwrap();
    }

    #[test]
    fn discovers_endpoint_from_runtime_files() {
        let dir =
            std::env::temp_dir().join(format!("soloist-disc-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ws.addr"), "127.0.0.1\n").unwrap();
        std::fs::write(dir.join("ws.port"), "49213\n").unwrap();
        assert_eq!(discover_ws_endpoint(&dir).unwrap(), "ws://127.0.0.1:49213");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_non_loopback_and_zero_port_endpoints() {
        let dir =
            std::env::temp_dir().join(format!("soloist-bad-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ws.addr"), "192.168.1.20\n").unwrap();
        std::fs::write(dir.join("ws.port"), "49213\n").unwrap();
        assert!(matches!(
            discover_ws_endpoint(&dir),
            Err(SoloistError::InvalidEndpoint(_))
        ));
        std::fs::write(dir.join("ws.addr"), "example.com\n").unwrap();
        assert!(matches!(
            discover_ws_endpoint(&dir),
            Err(SoloistError::InvalidEndpoint(_))
        ));
        std::fs::write(dir.join("ws.addr"), "127.0.0.1\n").unwrap();
        std::fs::write(dir.join("ws.port"), "0\n").unwrap();
        assert!(matches!(
            discover_ws_endpoint(&dir),
            Err(SoloistError::InvalidEndpoint(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
