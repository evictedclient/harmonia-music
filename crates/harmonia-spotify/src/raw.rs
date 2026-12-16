//! Raw Spotify Web API response shapes.
//!
//! Everything is optional or defaulted: Development Mode apps in 2026 omit
//! fields and sections that older docs show. Mapping into canonical
//! `harmonia-protocol` models happens in `api.rs`.

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyImage {
    pub url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyArtistRef {
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyAlbumLite {
    pub id: Option<String>,
    pub name: Option<String>,
    pub images: Vec<SpotifyImage>,
    pub release_date: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyTrack {
    pub id: Option<String>,
    pub uri: Option<String>,
    pub name: Option<String>,
    pub artists: Vec<SpotifyArtistRef>,
    pub album: Option<SpotifyAlbumLite>,
    pub duration_ms: u64,
    pub explicit: bool,
    pub preview_url: Option<String>,
    pub is_playable: Option<bool>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub is_local: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyPage<T> {
    pub items: Vec<Option<T>>,
    pub next: Option<String>,
    pub total: Option<u64>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyAlbum {
    pub id: Option<String>,
    pub uri: Option<String>,
    pub name: Option<String>,
    pub artists: Vec<SpotifyArtistRef>,
    pub images: Vec<SpotifyImage>,
    pub release_date: Option<String>,
    pub total_tracks: u32,
    pub tracks: Option<SpotifyPage<SpotifyTrack>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpotifyArtist {
    pub id: Option<String>,
    pub uri: Option<String>,
    pub name: Option<String>,
    pub images: Vec<SpotifyImage>,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SavedTrackEntry {
    pub track: Option<SpotifyTrack>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SavedAlbumEntry {
    pub album: Option<SpotifyAlbum>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RecentlyPlayedEntry {
    pub track: Option<SpotifyTrack>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RecentlyPlayedRaw {
    pub items: Vec<RecentlyPlayedEntry>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct FollowedArtistsRaw {
    pub artists: Option<SpotifyPage<SpotifyArtist>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SearchRaw {
    pub tracks: Option<SpotifyPage<SpotifyTrack>>,
    pub albums: Option<SpotifyPage<SpotifyAlbum>>,
    pub artists: Option<SpotifyPage<SpotifyArtist>>,
    pub playlists: Option<SpotifyPage<Value>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DevicesRaw {
    pub devices: Vec<Value>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SnapshotRaw {
    pub snapshot_id: Option<String>,
}
