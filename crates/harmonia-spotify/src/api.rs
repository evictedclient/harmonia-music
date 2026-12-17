//! Spotify Web API client targeting the 2026 Development Mode surface.
//!
//! All methods take a bearer access token from the caller. Token storage,
//! encryption and refresh are the backend's job (`OAuthClient::refresh_token`).

use crate::error::{spotify_error_message, SpotifyError};
use crate::oauth::default_http_client;
use crate::raw::*;
use harmonia_protocol::{
    AlbumDetail, AlbumRef, AlbumSummary, Artist, ArtistDetail, ArtistRef, ConnectDevice,
    ConnectDevicesResponse, CreatePlaylistRequest, PlaybackStatus, PlaylistDetail, PlaylistSummary,
    RepeatMode, SavedItemsResponse, SearchResults, SnapshotIdResponse, SpotifyPlayerState,
    SpotifyProfile, Track,
};
use reqwest::Method;
use serde_json::{json, Map, Value};
use std::time::Duration;

pub const DEFAULT_API_BASE: &str = "https://api.spotify.com/v1";

#[derive(Debug, Clone)]
pub struct SpotifyApi {
    http: reqwest::Client,
    base_url: String,
}

impl SpotifyApi {
    pub fn new() -> Result<Self, SpotifyError> {
        Ok(Self {
            http: default_http_client()?,
            base_url: DEFAULT_API_BASE.to_string(),
        })
    }

    /// Build a client with a custom HTTP client and base URL (tests, proxies).
    pub fn with_client(http: reqwest::Client, base_url: impl Into<String>) -> Self {
        Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    // -- low-level request helpers -----------------------------------------

    async fn check(response: reqwest::Response) -> Result<reqwest::Response, SpotifyError> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let body = response.text().await.unwrap_or_default();
        let message = spotify_error_message(&body);
        Err(match status.as_u16() {
            401 => SpotifyError::Unauthorized,
            403 => SpotifyError::Forbidden { message },
            404 => SpotifyError::NotFound,
            429 => SpotifyError::RateLimited { retry_after },
            400 | 422 => SpotifyError::BadRequest(message),
            code => SpotifyError::Upstream {
                status: code,
                message,
            },
        })
    }

    async fn request(
        &self,
        method: Method,
        token: &str,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<reqwest::Response, SpotifyError> {
        let mut builder = self
            .http
            .request(method, self.url(path))
            .bearer_auth(token)
            .header("Accept", "application/json");
        if !query.is_empty() {
            builder = builder.query(query);
        }
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        let response = builder
            .send()
            .await
            .map_err(|e| SpotifyError::Transport(e.to_string()))?;
        Self::check(response).await
    }

    async fn get_value(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Value, SpotifyError> {
        let response = self.request(Method::GET, token, path, query, None).await?;
        let bytes = response
            .bytes()
            .await
            .map_err(|e| SpotifyError::Transport(e.to_string()))?;
        serde_json::from_slice(&bytes).map_err(|e| SpotifyError::Decode(format!("{path}: {e}")))
    }

    async fn get_typed<T: serde::de::DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, SpotifyError> {
        let value = self.get_value(token, path, query).await?;
        serde_json::from_value(value).map_err(|e| SpotifyError::Decode(format!("{path}: {e}")))
    }

    async fn send_empty(
        &self,
        method: Method,
        token: &str,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<(), SpotifyError> {
        let response = self.request(method, token, path, query, body).await?;
        let _ = response.bytes().await;
        Ok(())
    }

    async fn send_json(
        &self,
        method: Method,
        token: &str,
        path: &str,
        query: &[(&str, String)],
        body: Option<Value>,
    ) -> Result<Value, SpotifyError> {
        let response = self.request(method, token, path, query, body).await?;
        let bytes = response
            .bytes()
            .await
            .map_err(|e| SpotifyError::Transport(e.to_string()))?;
        if bytes.is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&bytes).map_err(|e| SpotifyError::Decode(format!("{path}: {e}")))
    }

    // -- account ------------------------------------------------------------

    pub async fn current_user(&self, token: &str) -> Result<SpotifyProfile, SpotifyError> {
        let value = self.get_value(token, "/me", &[]).await?;
        Ok(map_profile(&value))
    }

    // -- catalogue ----------------------------------------------------------

    /// Search the catalogue. `limit` is clamped to 1..=10 (the 2026 maximum).
    pub async fn search(
        &self,
        token: &str,
        query: &str,
        types: &[&str],
        limit: u8,
        offset: u32,
        me_id: Option<&str>,
    ) -> Result<SearchResults, SpotifyError> {
        let allowed = ["track", "album", "artist", "playlist"];
        let mut clean_types: Vec<&str> = Vec::new();
        for t in types {
            let lower = t.trim().to_ascii_lowercase();
            if let Some(found) = allowed.iter().find(|a| **a == lower) {
                if !clean_types.contains(found) {
                    clean_types.push(found);
                }
            }
        }
        if clean_types.is_empty() {
            clean_types.extend_from_slice(&allowed);
        }
        let limit = limit.clamp(1, 10);
        let q = [
            ("q", query.to_string()),
            ("type", clean_types.join(",")),
            ("limit", limit.to_string()),
            ("offset", offset.to_string()),
        ];
        let raw: SearchRaw = self.get_typed(token, "/search", &q).await?;
        let mut results = SearchResults {
            query: query.to_string(),
            ..Default::default()
        };
        let offset_now = offset;
        if let Some(page) = raw.tracks {
            let count = page.items.iter().flatten().count();
            results.tracks = page.items.iter().flatten().filter_map(map_track).collect();
            results.next_offset = next_offset(&page, offset_now, count);
        }
        if let Some(page) = raw.albums {
            let count = page.items.iter().flatten().count();
            results.albums = page.items.iter().flatten().filter_map(map_album).collect();
            if results.next_offset.is_none() {
                results.next_offset = next_offset(&page, offset_now, count);
            }
        }
        if let Some(page) = raw.artists {
            let count = page.items.iter().flatten().count();
            results.artists = page.items.iter().flatten().map(map_artist).collect();
            if results.next_offset.is_none() {
                results.next_offset = next_offset(&page, offset_now, count);
            }
        }
        if let Some(page) = raw.playlists {
            let count = page.items.iter().flatten().count();
            results.playlists = page
                .items
                .iter()
                .flatten()
                .map(|p| map_playlist(p, me_id))
                .collect();
            if results.next_offset.is_none() {
                results.next_offset = next_offset(&page, offset_now, count);
            }
        }
        Ok(results)
    }

    pub async fn user_playlists(
        &self,
        token: &str,
        me_id: Option<&str>,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<PlaylistSummary>, SpotifyError> {
        let q = [
            ("limit", limit.clamp(1, 50).to_string()),
            ("offset", offset.to_string()),
        ];
        let value = self.get_value(token, "/me/playlists", &q).await?;
        let items = value
            .get("items")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        Ok(items
            .iter()
            .filter(|v| !v.is_null())
            .map(|v| map_playlist(v, me_id))
            .collect())
    }

    pub async fn saved_tracks(
        &self,
        token: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<Track>, SpotifyError> {
        let q = [
            ("limit", limit.clamp(1, 50).to_string()),
            ("offset", offset.to_string()),
        ];
        let page: SpotifyPage<SavedTrackEntry> = self.get_typed(token, "/me/tracks", &q).await?;
        Ok(page
            .items
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.track)
            .filter_map(|t| map_track(&t))
            .collect())
    }

    pub async fn saved_albums(
        &self,
        token: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<AlbumSummary>, SpotifyError> {
        let q = [
            ("limit", limit.clamp(1, 50).to_string()),
            ("offset", offset.to_string()),
        ];
        let page: SpotifyPage<SavedAlbumEntry> = self.get_typed(token, "/me/albums", &q).await?;
        Ok(page
            .items
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.album)
            .filter_map(|a| map_album(&a))
            .collect())
    }

    pub async fn followed_artists(
        &self,
        token: &str,
        limit: u32,
    ) -> Result<Vec<Artist>, SpotifyError> {
        let q = [
            ("type", "artist".to_string()),
            ("limit", limit.clamp(1, 50).to_string()),
        ];
        let raw: FollowedArtistsRaw = self.get_typed(token, "/me/following", &q).await?;
        Ok(raw
            .artists
            .map(|page| {
                page.items
                    .into_iter()
                    .flatten()
                    .map(|a| map_artist(&a))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn top_tracks(&self, token: &str, limit: u32) -> Result<Vec<Track>, SpotifyError> {
        let q = [
            ("limit", limit.clamp(1, 50).to_string()),
            ("time_range", "medium_term".to_string()),
        ];
        let page: SpotifyPage<SpotifyTrack> = self.get_typed(token, "/me/top/tracks", &q).await?;
        Ok(page
            .items
            .into_iter()
            .flatten()
            .filter_map(|t| map_track(&t))
            .collect())
    }

    pub async fn top_artists(&self, token: &str, limit: u32) -> Result<Vec<Artist>, SpotifyError> {
        let q = [
            ("limit", limit.clamp(1, 50).to_string()),
            ("time_range", "medium_term".to_string()),
        ];
        let page: SpotifyPage<SpotifyArtist> = self.get_typed(token, "/me/top/artists", &q).await?;
        Ok(page
            .items
            .into_iter()
            .flatten()
            .map(|a| map_artist(&a))
            .collect())
    }

    pub async fn recently_played(
        &self,
        token: &str,
        limit: u32,
    ) -> Result<Vec<Track>, SpotifyError> {
        let q = [("limit", limit.clamp(1, 50).to_string())];
        let raw: RecentlyPlayedRaw = self
            .get_typed(token, "/me/player/recently-played", &q)
            .await?;
        Ok(raw
            .items
            .into_iter()
            .filter_map(|entry| entry.track)
            .filter_map(|t| map_track(&t))
            .collect())
    }

    pub async fn album(&self, token: &str, id: &str) -> Result<AlbumDetail, SpotifyError> {
        validate_id(id)?;
        let raw: SpotifyAlbum = self.get_typed(token, &format!("/albums/{id}"), &[]).await?;
        let album =
            map_album(&raw).ok_or_else(|| SpotifyError::Decode("album missing id".into()))?;
        let had_embedded_tracks = raw.tracks.is_some();
        let mut tracks: Vec<Track> = raw
            .tracks
            .map(|page| {
                page.items
                    .into_iter()
                    .flatten()
                    .filter_map(|mut t| {
                        // Album track objects omit album fields; fill from parent.
                        if t.album.is_none() {
                            t.album = Some(SpotifyAlbumLite {
                                id: raw.id.clone(),
                                name: raw.name.clone(),
                                images: raw.images.clone(),
                                release_date: raw.release_date.clone(),
                            });
                        }
                        map_track(&t)
                    })
                    .collect()
            })
            .unwrap_or_default();
        if tracks.is_empty() && album.total_tracks > 0 && !had_embedded_tracks {
            // Some apps omit embedded tracks; try the dedicated endpoint.
            let q = [("limit", "50".to_string()), ("offset", "0".to_string())];
            if let Ok(page) = self
                .get_typed::<SpotifyPage<SpotifyTrack>>(token, &format!("/albums/{id}/tracks"), &q)
                .await
            {
                tracks = page
                    .items
                    .into_iter()
                    .flatten()
                    .filter_map(|mut t| {
                        if t.album.is_none() {
                            t.album = Some(SpotifyAlbumLite {
                                id: raw.id.clone(),
                                name: raw.name.clone(),
                                images: raw.images.clone(),
                                release_date: raw.release_date.clone(),
                            });
                        }
                        map_track(&t)
                    })
                    .collect();
            }
        }
        Ok(AlbumDetail { album, tracks })
    }

    pub async fn artist_albums(
        &self,
        token: &str,
        id: &str,
    ) -> Result<Vec<AlbumSummary>, SpotifyError> {
        validate_id(id)?;
        let q = [
            ("include_groups", "album,single".to_string()),
            ("limit", "30".to_string()),
        ];
        let page: SpotifyPage<SpotifyAlbum> = self
            .get_typed(token, &format!("/artists/{id}/albums"), &q)
            .await?;
        Ok(page
            .items
            .into_iter()
            .flatten()
            .filter_map(|a| map_album(&a))
            .collect())
    }

    pub async fn artist(&self, token: &str, id: &str) -> Result<ArtistDetail, SpotifyError> {
        validate_id(id)?;
        let raw: SpotifyArtist = self
            .get_typed(token, &format!("/artists/{id}"), &[])
            .await?;
        let artist = map_artist(&raw);
        let albums = match self.artist_albums(token, id).await {
            Ok(albums) => albums,
            Err(e) if e.is_unavailable() => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(ArtistDetail { artist, albums })
    }

    pub async fn track(&self, token: &str, id: &str) -> Result<Track, SpotifyError> {
        validate_id(id)?;
        let raw: SpotifyTrack = self.get_typed(token, &format!("/tracks/{id}"), &[]).await?;
        map_track(&raw).ok_or_else(|| SpotifyError::Decode("track missing identity".into()))
    }

    // -- playlists ----------------------------------------------------------

    pub async fn playlist_detail(
        &self,
        token: &str,
        id: &str,
        me_id: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> Result<PlaylistDetail, SpotifyError> {
        validate_id(id)?;
        let limit = limit.clamp(1, 100);
        let raw = self
            .get_value(token, &format!("/playlists/{id}"), &[])
            .await?;
        let playlist = map_playlist(&raw, me_id);

        // 2026 responses use `items`; older/grandfathered apps may use `tracks`.
        let embedded_key = if raw.get("items").is_some() {
            Some("items")
        } else if raw.get("tracks").is_some() {
            Some("tracks")
        } else {
            None
        };
        let embedded_present = embedded_key
            .and_then(|key| raw.get(key))
            .and_then(|p| p.get("items"))
            .and_then(Value::as_array)
            .is_some();

        if offset == 0 && embedded_present {
            let page = raw
                .get(embedded_key.unwrap())
                .cloned()
                .unwrap_or(Value::Null);
            return Ok(PlaylistDetail {
                playlist,
                tracks: map_playlist_items_value(&page),
                items_available: true,
                next_offset: next_offset_value(&page, 0),
            });
        }

        // Fetch a page from the dedicated items endpoint. This works for
        // owned/collaborative playlists; for others Spotify returns 403/404.
        match self.playlist_items(token, id, offset, limit).await {
            Ok((tracks, next)) => Ok(PlaylistDetail {
                playlist,
                tracks,
                items_available: true,
                next_offset: next,
            }),
            Err(SpotifyError::Unauthorized) => Err(SpotifyError::Unauthorized),
            Err(e) if e.is_unavailable() || embedded_present => Ok(PlaylistDetail {
                playlist,
                tracks: Vec::new(),
                items_available: false,
                next_offset: None,
            }),
            Err(e) => Err(e),
        }
    }

    /// Fetch one page of `/playlists/{id}/items`.
    pub async fn playlist_items(
        &self,
        token: &str,
        id: &str,
        offset: u32,
        limit: u32,
    ) -> Result<(Vec<Track>, Option<u32>), SpotifyError> {
        validate_id(id)?;
        let q = [
            ("limit", limit.clamp(1, 100).to_string()),
            ("offset", offset.to_string()),
        ];
        let page = self
            .get_value(token, &format!("/playlists/{id}/items"), &q)
            .await?;
        Ok((
            map_playlist_items_value(&page),
            next_offset_value(&page, offset),
        ))
    }

    pub async fn create_playlist(
        &self,
        token: &str,
        me_id: Option<&str>,
        req: &CreatePlaylistRequest,
    ) -> Result<PlaylistSummary, SpotifyError> {
        let mut body = Map::new();
        body.insert("name".into(), json!(req.name));
        if let Some(desc) = &req.description {
            body.insert("description".into(), json!(desc));
        }
        if let Some(public) = req.public {
            body.insert("public".into(), json!(public));
        }
        let value = self
            .send_json(
                Method::POST,
                token,
                "/me/playlists",
                &[],
                Some(Value::Object(body)),
            )
            .await?;
        Ok(map_playlist(&value, me_id))
    }

    pub async fn add_playlist_items(
        &self,
        token: &str,
        playlist_id: &str,
        uris: &[String],
        position: Option<u32>,
    ) -> Result<SnapshotIdResponse, SpotifyError> {
        validate_id(playlist_id)?;
        let mut body = Map::new();
        body.insert("uris".into(), json!(uris));
        if let Some(position) = position {
            body.insert("position".into(), json!(position));
        }
        let value = self
            .send_json(
                Method::POST,
                token,
                &format!("/playlists/{playlist_id}/items"),
                &[],
                Some(Value::Object(body)),
            )
            .await?;
        Ok(map_snapshot(value))
    }

    pub async fn remove_playlist_items(
        &self,
        token: &str,
        playlist_id: &str,
        uris: &[String],
        snapshot_id: Option<&str>,
    ) -> Result<SnapshotIdResponse, SpotifyError> {
        validate_id(playlist_id)?;
        let items: Vec<Value> = uris.iter().map(|uri| json!({ "uri": uri })).collect();
        let mut body = Map::new();
        body.insert("items".into(), json!(items));
        if let Some(snapshot_id) = snapshot_id {
            body.insert("snapshot_id".into(), json!(snapshot_id));
        }
        let value = self
            .send_json(
                Method::DELETE,
                token,
                &format!("/playlists/{playlist_id}/items"),
                &[],
                Some(Value::Object(body)),
            )
            .await?;
        Ok(map_snapshot(value))
    }

    pub async fn reorder_playlist_items(
        &self,
        token: &str,
        playlist_id: &str,
        range_start: u32,
        insert_before: u32,
        range_length: Option<u32>,
        snapshot_id: Option<&str>,
    ) -> Result<SnapshotIdResponse, SpotifyError> {
        validate_id(playlist_id)?;
        let mut body = Map::new();
        body.insert("range_start".into(), json!(range_start));
        body.insert("insert_before".into(), json!(insert_before));
        if let Some(len) = range_length {
            body.insert("range_length".into(), json!(len));
        }
        if let Some(snapshot_id) = snapshot_id {
            body.insert("snapshot_id".into(), json!(snapshot_id));
        }
        let value = self
            .send_json(
                Method::PUT,
                token,
                &format!("/playlists/{playlist_id}/items"),
                &[],
                Some(Value::Object(body)),
            )
            .await?;
        Ok(map_snapshot(value))
    }

    // -- generic library endpoints (2026) -----------------------------------

    pub async fn library_contains(
        &self,
        token: &str,
        uris: &[String],
    ) -> Result<SavedItemsResponse, SpotifyError> {
        let q = [("uris", uris.join(","))];
        let response = self
            .request(Method::GET, token, "/me/library/contains", &q, None)
            .await?;
        let saved: Vec<bool> = response
            .json()
            .await
            .map_err(|e| SpotifyError::Decode(format!("library contains: {e}")))?;
        Ok(SavedItemsResponse { saved })
    }

    pub async fn library_save(&self, token: &str, uris: &[String]) -> Result<(), SpotifyError> {
        self.library_mutate(Method::PUT, token, uris).await
    }

    pub async fn library_remove(&self, token: &str, uris: &[String]) -> Result<(), SpotifyError> {
        self.library_mutate(Method::DELETE, token, uris).await
    }

    async fn library_mutate(
        &self,
        method: Method,
        token: &str,
        uris: &[String],
    ) -> Result<(), SpotifyError> {
        // The 2026 migration guide uses a JSON body; some deployments of the
        // generic endpoint accept `uris` only as a query parameter. Try the
        // body first, then fall back on a 400.
        let body = json!({ "uris": uris });
        match self
            .send_empty(method.clone(), token, "/me/library", &[], Some(body))
            .await
        {
            Ok(()) => Ok(()),
            Err(SpotifyError::BadRequest(_)) => {
                let q = [("uris", uris.join(","))];
                self.send_empty(method, token, "/me/library", &q, None)
                    .await
            }
            Err(e) => Err(e),
        }
    }

    // -- player / Connect ---------------------------------------------------

    pub async fn devices(&self, token: &str) -> Result<ConnectDevicesResponse, SpotifyError> {
        let value = self.get_value(token, "/me/player/devices", &[]).await?;
        let devices = value
            .get("devices")
            .and_then(Value::as_array)
            .map(|arr| arr.iter().filter_map(map_connect_device).collect())
            .unwrap_or_default();
        Ok(ConnectDevicesResponse { devices })
    }

    pub async fn player_state(
        &self,
        token: &str,
    ) -> Result<Option<SpotifyPlayerState>, SpotifyError> {
        let response = self
            .request(Method::GET, token, "/me/player", &[], None)
            .await?;
        if response.status() == reqwest::StatusCode::NO_CONTENT {
            return Ok(None);
        }
        let value: Value = response
            .json()
            .await
            .map_err(|e| SpotifyError::Decode(format!("player state: {e}")))?;
        if value.is_null() {
            return Ok(None);
        }
        Ok(Some(map_player_state(&value)))
    }

    pub async fn transfer_playback(
        &self,
        token: &str,
        device_id: &str,
        play: bool,
    ) -> Result<(), SpotifyError> {
        self.send_empty(
            Method::PUT,
            token,
            "/me/player",
            &[],
            Some(json!({ "device_ids": [device_id], "play": play })),
        )
        .await
    }

    pub async fn player_play(
        &self,
        token: &str,
        device_id: Option<&str>,
        uris: Option<&[String]>,
        context_uri: Option<&str>,
        offset_uri: Option<&str>,
        position_ms: Option<u64>,
    ) -> Result<(), SpotifyError> {
        let mut body = Map::new();
        if let Some(uris) = uris {
            body.insert("uris".into(), json!(uris));
        }
        if let Some(context) = context_uri {
            body.insert("context".into(), json!({ "uri": context }));
        }
        if let Some(offset) = offset_uri {
            body.insert("offset".into(), json!({ "uri": offset }));
        }
        if let Some(position) = position_ms {
            body.insert("position_ms".into(), json!(position));
        }
        let query = device_query(device_id);
        let body = if body.is_empty() {
            None
        } else {
            Some(Value::Object(body))
        };
        self.send_empty(Method::PUT, token, "/me/player/play", &query, body)
            .await
    }

    pub async fn player_pause(
        &self,
        token: &str,
        device_id: Option<&str>,
    ) -> Result<(), SpotifyError> {
        self.send_empty(
            Method::PUT,
            token,
            "/me/player/pause",
            &device_query(device_id),
            None,
        )
        .await
    }

    pub async fn player_next(
        &self,
        token: &str,
        device_id: Option<&str>,
    ) -> Result<(), SpotifyError> {
        self.send_empty(
            Method::POST,
            token,
            "/me/player/next",
            &device_query(device_id),
            None,
        )
        .await
    }

    pub async fn player_previous(
        &self,
        token: &str,
        device_id: Option<&str>,
    ) -> Result<(), SpotifyError> {
        self.send_empty(
            Method::POST,
            token,
            "/me/player/previous",
            &device_query(device_id),
            None,
        )
        .await
    }

    pub async fn player_seek(
        &self,
        token: &str,
        device_id: Option<&str>,
        position_ms: u64,
    ) -> Result<(), SpotifyError> {
        let mut query = device_query(device_id);
        query.push(("position_ms", position_ms.to_string()));
        self.send_empty(Method::PUT, token, "/me/player/seek", &query, None)
            .await
    }

    pub async fn player_volume(
        &self,
        token: &str,
        device_id: Option<&str>,
        volume: u8,
    ) -> Result<(), SpotifyError> {
        let mut query = device_query(device_id);
        query.push(("volume_percent", volume.min(100).to_string()));
        self.send_empty(Method::PUT, token, "/me/player/volume", &query, None)
            .await
    }

    pub async fn player_shuffle(
        &self,
        token: &str,
        device_id: Option<&str>,
        enabled: bool,
    ) -> Result<(), SpotifyError> {
        let mut query = device_query(device_id);
        query.push(("state", enabled.to_string()));
        self.send_empty(Method::PUT, token, "/me/player/shuffle", &query, None)
            .await
    }

    pub async fn player_repeat(
        &self,
        token: &str,
        device_id: Option<&str>,
        mode: RepeatMode,
    ) -> Result<(), SpotifyError> {
        let state = match mode {
            RepeatMode::Off => "off",
            RepeatMode::Context => "context",
            RepeatMode::Track => "track",
        };
        let mut query = device_query(device_id);
        query.push(("state", state.to_string()));
        self.send_empty(Method::PUT, token, "/me/player/repeat", &query, None)
            .await
    }

    pub async fn player_add_to_queue(
        &self,
        token: &str,
        device_id: Option<&str>,
        uri: &str,
    ) -> Result<(), SpotifyError> {
        let mut query = device_query(device_id);
        query.push(("uri", uri.to_string()));
        self.send_empty(Method::POST, token, "/me/player/queue", &query, None)
            .await
    }
}

fn validate_id(id: &str) -> Result<(), SpotifyError> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(SpotifyError::Invalid(format!("bad Spotify id: {id:?}")));
    }
    Ok(())
}

fn device_query(device_id: Option<&str>) -> Vec<(&'static str, String)> {
    device_id
        .map(|id| vec![("device_id", id.to_string())])
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Mapping: Spotify JSON -> canonical harmonia-protocol models
// ---------------------------------------------------------------------------

pub fn map_profile(value: &Value) -> SpotifyProfile {
    SpotifyProfile {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        display_name: value
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Spotify listener")
            .to_string(),
        image_url: image_url(value.get("images")),
        product: value
            .get("product")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

fn image_url(images: Option<&Value>) -> Option<String> {
    images
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find_map(|img| img.get("url").and_then(Value::as_str))
        })
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn image_url_list(images: &[SpotifyImage]) -> Option<String> {
    images
        .iter()
        .find(|img| !img.url.is_empty())
        .map(|img| img.url.clone())
}

fn map_artist_ref(a: &SpotifyArtistRef) -> ArtistRef {
    let name = a.name.clone().unwrap_or_else(|| "Unknown artist".into());
    let id = a.id.clone().unwrap_or_default();
    ArtistRef { id, name }
}

pub fn map_track(t: &SpotifyTrack) -> Option<Track> {
    let uri = t
        .uri
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| t.id.as_ref().map(|id| format!("spotify:track:{id}")))?;
    let id =
        t.id.clone()
            .filter(|s| !s.is_empty())
            .or_else(|| uri.rsplit(':').next().map(str::to_string))
            .unwrap_or_else(|| uri.clone());
    let album_lite = t.album.clone().unwrap_or_default();
    let album_id = album_lite.id.clone().unwrap_or_default();
    let album_name = album_lite.name.clone().unwrap_or_else(|| "Single".into());
    let album_cover = image_url_list(&album_lite.images);
    let artists: Vec<ArtistRef> = t.artists.iter().map(map_artist_ref).collect();
    let cover_url = album_cover.or_else(|| None);
    Some(Track {
        id,
        uri,
        title: t
            .name
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Untitled".into()),
        artists,
        album: AlbumRef {
            id: album_id,
            name: album_name,
            cover_url: cover_url.clone(),
        },
        cover_url,
        duration_ms: t.duration_ms,
        explicit: t.explicit,
        preview_url: t.preview_url.clone(),
        is_playable: t.is_playable,
    })
}

pub fn map_album(a: &SpotifyAlbum) -> Option<AlbumSummary> {
    let id = a.id.clone().filter(|s| !s.is_empty())?;
    Some(AlbumSummary {
        uri: a
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:album:{id}")),
        id,
        name: a.name.clone().unwrap_or_else(|| "Untitled album".into()),
        artists: a.artists.iter().map(map_artist_ref).collect(),
        cover_url: image_url_list(&a.images),
        release_date: a.release_date.clone().unwrap_or_default(),
        total_tracks: a.total_tracks,
    })
}

pub fn map_artist(a: &SpotifyArtist) -> Artist {
    let id = a.id.clone().unwrap_or_default();
    Artist {
        uri: a
            .uri
            .clone()
            .unwrap_or_else(|| format!("spotify:artist:{id}")),
        id,
        name: a.name.clone().unwrap_or_else(|| "Unknown artist".into()),
        image_url: image_url_list(&a.images),
        genres: a.genres.clone(),
    }
}

pub fn map_playlist(value: &Value, me_id: Option<&str>) -> PlaylistSummary {
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let owner_id = value
        .pointer("/owner/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let owner_name = value
        .pointer("/owner/display_name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("Spotify")
        .to_string();
    let items = value.get("items").or_else(|| value.get("tracks"));
    let track_count = items
        .and_then(|v| v.get("total"))
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            items
                .and_then(|v| v.get("items"))
                .and_then(Value::as_array)
                .map(|a| a.len() as u64)
                .unwrap_or(0)
        }) as u32;
    PlaylistSummary {
        uri: value
            .get("uri")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("spotify:playlist:{id}")),
        id,
        name: value
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled playlist")
            .to_string(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        owner_name,
        cover_url: image_url(value.get("images")),
        track_count,
        public: value
            .get("public")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        collaborative: value
            .get("collaborative")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        owned: me_id.is_some_and(|me| !me.is_empty() && me == owner_id),
    }
}

fn map_playlist_items_value(page: &Value) -> Vec<Track> {
    let entries = page
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut tracks = Vec::new();
    for entry in entries {
        let item = entry.get("item").or_else(|| entry.get("track"));
        let Some(item) = item else { continue };
        if item.is_null() {
            continue;
        }
        if item.get("type").and_then(Value::as_str) == Some("episode") {
            continue;
        }
        if let Ok(track) = serde_json::from_value::<SpotifyTrack>(item.clone()) {
            if let Some(mapped) = map_track(&track) {
                tracks.push(mapped);
            }
        }
    }
    tracks
}

fn next_offset<T>(page: &SpotifyPage<T>, offset: u32, returned: usize) -> Option<u32> {
    if page.next.is_some() && returned > 0 {
        Some(offset + returned as u32)
    } else {
        None
    }
}

fn next_offset_value(page: &Value, offset: u32) -> Option<u32> {
    let has_next = page.get("next").map(|n| !n.is_null()).unwrap_or(false);
    let returned = page
        .get("items")
        .and_then(Value::as_array)
        .map(|a| a.len())
        .unwrap_or(0);
    if has_next && returned > 0 {
        Some(offset + returned as u32)
    } else {
        None
    }
}

fn map_snapshot(value: Value) -> SnapshotIdResponse {
    SnapshotIdResponse {
        snapshot_id: value
            .get("snapshot_id")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

pub fn map_connect_device(value: &Value) -> Option<ConnectDevice> {
    let id = value.get("id").and_then(Value::as_str)?.to_string();
    Some(ConnectDevice {
        id,
        name: value
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Spotify device")
            .to_string(),
        device_type: value
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_string),
        is_active: value
            .get("is_active")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_private_session: value
            .get("is_private_session")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        is_restricted: value
            .get("is_restricted")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        volume_percent: value
            .get("volume_percent")
            .and_then(Value::as_u64)
            .map(|v| v.min(100) as u8),
    })
}

pub fn map_player_state(value: &Value) -> SpotifyPlayerState {
    let playing = value
        .get("is_playing")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let buffering = value
        .get("actions")
        .and_then(|a| a.get("disallows"))
        .is_some_and(|_| false);
    let device = value.get("device").and_then(map_connect_device);
    let track = if value
        .get("currently_playing_type")
        .and_then(Value::as_str)
        .is_some_and(|t| t != "track")
    {
        None
    } else {
        value
            .get("item")
            .cloned()
            .and_then(|v| serde_json::from_value::<SpotifyTrack>(v).ok())
            .and_then(|t| map_track(&t))
    };
    let repeat = match value.get("repeat_state").and_then(Value::as_str) {
        Some("context") => RepeatMode::Context,
        Some("track") => RepeatMode::Track,
        _ => RepeatMode::Off,
    };
    SpotifyPlayerState {
        device,
        status: if playing {
            PlaybackStatus::Playing
        } else if buffering {
            PlaybackStatus::Buffering
        } else {
            PlaybackStatus::Paused
        },
        track,
        context_uri: value
            .get("context")
            .and_then(|c| c.get("uri"))
            .and_then(Value::as_str)
            .map(str::to_string),
        position_ms: value
            .get("progress_ms")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        timestamp_ms: value
            .get("timestamp")
            .and_then(Value::as_i64)
            .unwrap_or_else(crate::oauth::now_ms),
        shuffle: value
            .get("shuffle_state")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        repeat,
        volume_percent: value
            .get("device")
            .and_then(|d| d.get("volume_percent"))
            .and_then(Value::as_u64)
            .map(|v| v.min(100) as u8),
    }
}

/// Clamp a search limit to the 2026 Development Mode maximum.
pub fn clamp_search_limit(limit: Option<u8>) -> u8 {
    limit.unwrap_or(5).clamp(1, 10)
}

/// Retry-After helper used by the backend.
pub fn retry_after_secs(err: &SpotifyError) -> Option<Duration> {
    match err {
        SpotifyError::RateLimited { retry_after } => {
            Some(Duration::from_secs(retry_after.unwrap_or(1).clamp(1, 60)))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track() -> Value {
        json!({
            "id": "track1",
            "uri": "spotify:track:track1",
            "name": "Tide Line",
            "artists": [{"id": "artist1", "name": "Aster"}, {"id": "artist2", "name": "Mira"}],
            "album": {"id": "album1", "name": "Harbour Lights", "images": [{"url": "https://img/cover.jpg"}]},
            "duration_ms": 210000,
            "explicit": false,
            "type": "track"
        })
    }

    #[test]
    fn maps_track_to_canonical() {
        let raw: SpotifyTrack = serde_json::from_value(sample_track()).unwrap();
        let track = map_track(&raw).unwrap();
        assert_eq!(track.id, "track1");
        assert_eq!(track.title, "Tide Line");
        assert_eq!(track.artist_line(), "Aster, Mira");
        assert_eq!(track.album.name, "Harbour Lights");
        assert_eq!(track.cover_url.as_deref(), Some("https://img/cover.jpg"));
        assert_eq!(track.duration_ms, 210000);
    }

    #[test]
    fn maps_track_missing_optional_fields() {
        let raw: SpotifyTrack =
            serde_json::from_value(json!({"id": "x", "name": "Minimal"})).unwrap();
        let track = map_track(&raw).unwrap();
        assert_eq!(track.uri, "spotify:track:x");
        assert_eq!(track.album.name, "Single");
        assert!(track.artists.is_empty());
    }

    #[test]
    fn playlist_ownership_and_renamed_items() {
        let me = "me";
        let value = json!({
            "id": "pl1", "uri": "spotify:playlist:pl1", "name": "Night Drive",
            "description": null, "owner": {"id": "me", "display_name": "Listener"},
            "images": [{"url": "https://img/pl.jpg"}],
            "items": {"total": 2, "items": [{"item": sample_track()}, {"item": null}]},
            "public": true, "collaborative": false
        });
        let pl = map_playlist(&value, Some(me));
        assert_eq!(pl.track_count, 2);
        assert!(pl.owned);
        assert!(pl.public);
        assert_eq!(
            map_playlist_items_value(value.get("items").unwrap()).len(),
            1
        );
        let other = map_playlist(&value, Some("someone-else"));
        assert!(!other.owned);
    }

    #[test]
    fn playlist_items_skip_episodes_and_nulls() {
        let page = json!({"items": [
            {"item": sample_track()},
            {"item": null},
            {"item": {"type": "episode", "id": "ep", "name": "Podcast"}},
            {"track": sample_track()}
        ], "next": "https://api.spotify.com/v1/playlists/pl1/items?offset=50&limit=50"});
        let tracks = map_playlist_items_value(&page);
        assert_eq!(tracks.len(), 2);
        assert_eq!(next_offset_value(&page, 0), Some(4));
    }

    #[test]
    fn player_state_mapping() {
        let state = map_player_state(&json!({
            "device": {"id": "dev1", "name": "Studio PC", "type": "computer", "is_active": true, "volume_percent": 64},
            "shuffle_state": true, "repeat_state": "context", "timestamp": 1700000000000i64,
            "progress_ms": 1234, "is_playing": true, "currently_playing_type": "track",
            "item": sample_track()
        }));
        assert_eq!(state.status, PlaybackStatus::Playing);
        assert!(state.shuffle);
        assert_eq!(state.repeat, RepeatMode::Context);
        assert_eq!(state.volume_percent, Some(64));
        assert_eq!(state.track.unwrap().id, "track1");
    }

    #[test]
    fn search_limit_contract() {
        assert_eq!(clamp_search_limit(None), 5);
        assert_eq!(clamp_search_limit(Some(50)), 10);
        assert_eq!(clamp_search_limit(Some(0)), 1);
    }
}
