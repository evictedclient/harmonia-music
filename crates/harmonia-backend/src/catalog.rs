//! Catalogue proxy: canonical Spotify reads and playlist/library mutations.
//!
//! Read endpoints are cached briefly per account. Sections that a Spotify
//! Development Mode app cannot access degrade to empty lists plus an
//! `unavailable` label instead of failing the whole page.

use crate::auth::AuthDevice;
use crate::error::AppError;
use crate::state::AppState;
use crate::tokens::{catalog_cache_key, invalidate_catalog, spotify_user_id, with_spotify_token};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use harmonia_protocol::{
    AddPlaylistItemsRequest, AlbumDetail, ArtistDetail, CreatePlaylistRequest, HomeFeed,
    LibraryItemsRequest, LibrarySnapshot, PlaylistDetail, PlaylistSummary,
    RemovePlaylistItemsRequest, ReorderPlaylistItemsRequest, SavedItemsResponse, SearchResults,
    SnapshotIdResponse, Track, MAX_BATCH_URIS, MAX_SEARCH_LIMIT,
};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

const TTL_HOME: Duration = Duration::from_secs(45);
const TTL_SEARCH: Duration = Duration::from_secs(30);
const TTL_LIBRARY: Duration = Duration::from_secs(45);
const TTL_PLAYLIST: Duration = Duration::from_secs(45);
const TTL_METADATA: Duration = Duration::from_secs(300);

fn cached<T: serde::de::DeserializeOwned>(state: &AppState, key: &str) -> Option<T> {
    state
        .cache()
        .get(key)
        .and_then(|value| serde_json::from_value(value).ok())
}

fn remember<T: serde::Serialize>(state: &AppState, key: String, value: &T, ttl: Duration) {
    if let Ok(json) = serde_json::to_value(value) {
        state.cache().put(key, json, ttl);
    }
}

/// Degrade a failed catalogue section to `None` + label, except auth/config
/// failures which must abort the request.
async fn section<T>(
    name: &str,
    unavailable: &mut Vec<String>,
    result: Result<T, AppError>,
) -> Result<Option<T>, AppError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err)
            if err.code == harmonia_protocol::error_codes::SPOTIFY_NOT_LINKED
                || err.code == "spotify_not_configured" =>
        {
            Err(err)
        }
        Err(err) => {
            tracing::info!(section = name, error = %err, "Spotify section unavailable");
            unavailable.push(name.to_string());
            Ok(None)
        }
    }
}

fn validate_uri(uri: &str) -> Result<(), AppError> {
    let trimmed = uri.trim();
    if trimmed.len() > 200
        || !trimmed.starts_with("spotify:")
        || trimmed.len() < 12
        || trimmed
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        || trimmed.contains(',')
    {
        return Err(AppError::validation("Invalid Spotify URI."));
    }
    Ok(())
}

fn validate_uris(uris: &[String], max: usize) -> Result<(), AppError> {
    if uris.is_empty() || uris.len() > max {
        return Err(AppError::validation(format!(
            "Provide between 1 and {max} Spotify URIs."
        )));
    }
    for uri in uris {
        validate_uri(uri)?;
    }
    Ok(())
}

fn validate_playlist_id(id: &str) -> Result<(), AppError> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(AppError::validation("Invalid playlist id."));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Home
// ---------------------------------------------------------------------------

pub async fn home(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<Json<HomeFeed>, AppError> {
    let integration = state.spotify()?;
    let account_id = &auth.account_id;
    let key = catalog_cache_key(account_id, "home");
    if let Some(cached) = cached::<HomeFeed>(&state, &key) {
        return Ok(Json(cached));
    }

    let me_id = spotify_user_id(&state, account_id).await?;
    let me = me_id.as_str();
    let api = &integration.api;
    let mut unavailable = Vec::new();

    let playlists = section(
        "Playlists",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.user_playlists(&token, Some(me), 20, 0).await
        })
        .await,
    )
    .await?;
    let recently_played = section(
        "Recently played",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.recently_played(&token, 20).await
        })
        .await,
    )
    .await?;
    let top_tracks = section(
        "Top tracks",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.top_tracks(&token, 10).await
        })
        .await,
    )
    .await?;
    let top_artists = section(
        "Top artists",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.top_artists(&token, 10).await
        })
        .await,
    )
    .await?;
    let saved_albums = section(
        "Saved albums",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.saved_albums(&token, 12, 0).await
        })
        .await,
    )
    .await?;

    let feed = HomeFeed {
        display_name: auth.account.display_name.clone(),
        playlists: playlists.unwrap_or_default(),
        recently_played: recently_played.unwrap_or_default(),
        top_tracks: top_tracks.unwrap_or_default(),
        top_artists: top_artists.unwrap_or_default(),
        saved_albums: saved_albums.unwrap_or_default(),
        unavailable,
    };
    remember(&state, key, &feed, TTL_HOME);
    Ok(Json(feed))
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: Option<String>,
    #[serde(rename = "type")]
    pub types: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

pub async fn search(
    State(state): State<AppState>,
    auth: AuthDevice,
    Query(params): Query<SearchQuery>,
) -> Result<Json<SearchResults>, AppError> {
    let integration = state.spotify()?;
    let query = params
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .ok_or_else(|| AppError::validation("Enter something to search for."))?
        .to_string();
    if query.chars().count() > 200 {
        return Err(AppError::validation(
            "Search text must be 200 characters or fewer.",
        ));
    }
    let limit = params.limit.unwrap_or(5).clamp(1, MAX_SEARCH_LIMIT as u32) as u8;
    let offset = params.offset.unwrap_or(0).min(1000);
    let mut type_list: Vec<String> = params
        .types
        .as_deref()
        .unwrap_or("track,album,artist,playlist")
        .split(',')
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| matches!(t.as_str(), "track" | "album" | "artist" | "playlist"))
        .collect();
    type_list.sort();
    type_list.dedup();
    if type_list.is_empty() {
        return Err(AppError::validation("Choose at least one search type."));
    }

    let key = catalog_cache_key(
        &auth.account_id,
        &format!("search:{limit}:{offset}:{}:{}", type_list.join(","), query),
    );
    if let Some(cached) = cached::<SearchResults>(&state, &key) {
        return Ok(Json(cached));
    }

    let me_id = spotify_user_id(&state, &auth.account_id).await?;
    let type_refs: Vec<&str> = type_list.iter().map(String::as_str).collect();
    let api = &integration.api;
    let query_ref = query.as_str();
    let me_ref = me_id.as_str();
    let types_ref: &[&str] = &type_refs;
    let results = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.search(&token, query_ref, types_ref, limit, offset, Some(me_ref))
            .await
    })
    .await?;
    remember(&state, key, &results, TTL_SEARCH);
    Ok(Json(results))
}

// ---------------------------------------------------------------------------
// Library
// ---------------------------------------------------------------------------

pub async fn library(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<Json<LibrarySnapshot>, AppError> {
    let integration = state.spotify()?;
    let account_id = &auth.account_id;
    let key = catalog_cache_key(account_id, "library");
    if let Some(cached) = cached::<LibrarySnapshot>(&state, &key) {
        return Ok(Json(cached));
    }
    let me_id = spotify_user_id(&state, account_id).await?;
    let me = me_id.as_str();
    let api = &integration.api;
    let mut unavailable = Vec::new();

    let playlists = section(
        "Playlists",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.user_playlists(&token, Some(me), 50, 0).await
        })
        .await,
    )
    .await?;
    let liked_tracks = section(
        "Liked songs",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.saved_tracks(&token, 50, 0).await
        })
        .await,
    )
    .await?;
    let saved_albums = section(
        "Saved albums",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.saved_albums(&token, 50, 0).await
        })
        .await,
    )
    .await?;
    let followed_artists = section(
        "Followed artists",
        &mut unavailable,
        with_spotify_token(&state, account_id, |token| async move {
            api.followed_artists(&token, 50).await
        })
        .await,
    )
    .await?;

    let snapshot = LibrarySnapshot {
        playlists: playlists.unwrap_or_default(),
        liked_tracks: liked_tracks.unwrap_or_default(),
        saved_albums: saved_albums.unwrap_or_default(),
        followed_artists: followed_artists.unwrap_or_default(),
        unavailable,
    };
    remember(&state, key, &snapshot, TTL_LIBRARY);
    Ok(Json(snapshot))
}

// ---------------------------------------------------------------------------
// Playlists
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    pub offset: Option<u32>,
}

pub async fn playlist_detail(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(playlist_id): Path<String>,
    Query(page): Query<PageQuery>,
) -> Result<Json<PlaylistDetail>, AppError> {
    validate_playlist_id(&playlist_id)?;
    let integration = state.spotify()?;
    let offset = page.offset.unwrap_or(0).min(10_000);
    let key = catalog_cache_key(
        &auth.account_id,
        &format!("playlist:{playlist_id}:{offset}"),
    );
    if let Some(cached) = cached::<PlaylistDetail>(&state, &key) {
        return Ok(Json(cached));
    }
    let me_id = spotify_user_id(&state, &auth.account_id).await?;
    let me_ref = me_id.as_str();
    let api = &integration.api;
    let id_ref = playlist_id.as_str();
    let detail = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.playlist_detail(&token, id_ref, Some(me_ref), offset, 50)
            .await
    })
    .await?;
    remember(&state, key, &detail, TTL_PLAYLIST);
    Ok(Json(detail))
}

pub async fn create_playlist(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<CreatePlaylistRequest>,
) -> Result<(StatusCode, Json<PlaylistSummary>), AppError> {
    let integration = state.spotify()?;
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(|c| c.is_control()) {
        return Err(AppError::validation(
            "Playlist name must be between 1 and 100 characters.",
        ));
    }
    if let Some(desc) = &req.description {
        if desc.chars().count() > 300 || desc.chars().any(|c| c.is_control() && c != '\n') {
            return Err(AppError::validation(
                "Playlist description must be 300 characters or fewer.",
            ));
        }
    }
    let me_id = spotify_user_id(&state, &auth.account_id).await?;
    let clean_req = CreatePlaylistRequest {
        name: name.to_string(),
        description: req
            .description
            .as_ref()
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty()),
        public: req.public,
    };
    let api = &integration.api;
    let summary = with_spotify_token(&state, &auth.account_id, |token| {
        let me = me_id.as_str();
        let clean = &clean_req;
        async move { api.create_playlist(&token, Some(me), clean).await }
    })
    .await?;
    invalidate_catalog(&state, &auth.account_id);
    Ok((StatusCode::CREATED, Json(summary)))
}

pub async fn add_playlist_items(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(playlist_id): Path<String>,
    Json(req): Json<AddPlaylistItemsRequest>,
) -> Result<(StatusCode, Json<SnapshotIdResponse>), AppError> {
    validate_playlist_id(&playlist_id)?;
    validate_uris(&req.uris, 100)?;
    let integration = state.spotify()?;
    let api = &integration.api;
    let id_ref = playlist_id.as_str();
    let uris: &[String] = req.uris.as_slice();
    let position = req.position;
    let result = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.add_playlist_items(&token, id_ref, uris, position).await
    })
    .await?;
    invalidate_catalog(&state, &auth.account_id);
    Ok((StatusCode::CREATED, Json(result)))
}

pub async fn remove_playlist_items(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(playlist_id): Path<String>,
    Json(req): Json<RemovePlaylistItemsRequest>,
) -> Result<Json<SnapshotIdResponse>, AppError> {
    validate_playlist_id(&playlist_id)?;
    validate_uris(&req.uris, 100)?;
    let integration = state.spotify()?;
    let api = &integration.api;
    let id_ref = playlist_id.as_str();
    let uris: &[String] = req.uris.as_slice();
    let snapshot = req.snapshot_id.as_deref();
    let result = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.remove_playlist_items(&token, id_ref, uris, snapshot)
            .await
    })
    .await?;
    invalidate_catalog(&state, &auth.account_id);
    Ok(Json(result))
}

pub async fn reorder_playlist_items(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(playlist_id): Path<String>,
    Json(req): Json<ReorderPlaylistItemsRequest>,
) -> Result<Json<SnapshotIdResponse>, AppError> {
    validate_playlist_id(&playlist_id)?;
    let integration = state.spotify()?;
    let api = &integration.api;
    let id_ref = playlist_id.as_str();
    let snapshot = req.snapshot_id.as_deref();
    let range_start = req.range_start;
    let insert_before = req.insert_before;
    let range_length = req.range_length;
    let result = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.reorder_playlist_items(
            &token,
            id_ref,
            range_start,
            insert_before,
            range_length,
            snapshot,
        )
        .await
    })
    .await?;
    invalidate_catalog(&state, &auth.account_id);
    Ok(Json(result))
}

// ---------------------------------------------------------------------------
// Albums, artists, tracks
// ---------------------------------------------------------------------------

pub async fn album(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(album_id): Path<String>,
) -> Result<Json<AlbumDetail>, AppError> {
    let integration = state.spotify()?;
    let key = catalog_cache_key(&auth.account_id, &format!("album:{album_id}"));
    if let Some(cached) = cached::<AlbumDetail>(&state, &key) {
        return Ok(Json(cached));
    }
    let api = &integration.api;
    let id_ref = album_id.as_str();
    let detail = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.album(&token, id_ref).await
    })
    .await?;
    remember(&state, key, &detail, TTL_METADATA);
    Ok(Json(detail))
}

pub async fn artist(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(artist_id): Path<String>,
) -> Result<Json<ArtistDetail>, AppError> {
    let integration = state.spotify()?;
    let key = catalog_cache_key(&auth.account_id, &format!("artist:{artist_id}"));
    if let Some(cached) = cached::<ArtistDetail>(&state, &key) {
        return Ok(Json(cached));
    }
    let api = &integration.api;
    let id_ref = artist_id.as_str();
    let detail = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.artist(&token, id_ref).await
    })
    .await?;
    remember(&state, key, &detail, TTL_METADATA);
    Ok(Json(detail))
}

pub async fn track(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(track_id): Path<String>,
) -> Result<Json<Track>, AppError> {
    let integration = state.spotify()?;
    let key = catalog_cache_key(&auth.account_id, &format!("track:{track_id}"));
    if let Some(cached) = cached::<Track>(&state, &key) {
        return Ok(Json(cached));
    }
    let api = &integration.api;
    let id_ref = track_id.as_str();
    let item = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.track(&token, id_ref).await
    })
    .await?;
    remember(&state, key, &item, TTL_METADATA);
    Ok(Json(item))
}

// ---------------------------------------------------------------------------
// Generic library (2026 endpoints)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct ContainsQuery {
    pub uris: Option<String>,
}

pub async fn library_contains(
    State(state): State<AppState>,
    auth: AuthDevice,
    Query(query): Query<ContainsQuery>,
) -> Result<Json<SavedItemsResponse>, AppError> {
    let integration = state.spotify()?;
    let raw = query.uris.unwrap_or_default();
    let uris: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    validate_uris(&uris, MAX_BATCH_URIS)?;
    let api = &integration.api;
    let uris_ref: &[String] = uris.as_slice();
    let saved = with_spotify_token(&state, &auth.account_id, |token| async move {
        api.library_contains(&token, uris_ref).await
    })
    .await?;
    Ok(Json(saved))
}

pub async fn library_save(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<LibraryItemsRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    validate_uris(&req.uris, MAX_BATCH_URIS)?;
    let api = &integration.api;
    let uris: &[String] = req.uris.as_slice();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.library_save(&token, uris).await
    })
    .await?;
    invalidate_catalog(&state, &auth.account_id);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn library_remove(
    State(state): State<AppState>,
    auth: AuthDevice,
    Json(req): Json<LibraryItemsRequest>,
) -> Result<StatusCode, AppError> {
    let integration = state.spotify()?;
    validate_uris(&req.uris, MAX_BATCH_URIS)?;
    let api = &integration.api;
    let uris: &[String] = req.uris.as_slice();
    with_spotify_token(&state, &auth.account_id, |token| async move {
        api.library_remove(&token, uris).await
    })
    .await?;
    invalidate_catalog(&state, &auth.account_id);
    Ok(StatusCode::NO_CONTENT)
}

// Keep the JSON helper referenced in builds without warnings disabled.
#[allow(dead_code)]
fn _value_type_hint(_: Value) {}
