//! Playback history persistence and REST reads.

use crate::auth::AuthDevice;
use crate::db::now_ms;
use crate::error::AppError;
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::Json;
use harmonia_protocol::{HistoryEntry, HistoryPage, Track};
use serde::Deserialize;
use sqlx::Row;

/// Validate a track before storing it in history (also used by WS append).
pub fn validate_history_track(track: &Track) -> Result<(), AppError> {
    let uri = track.uri.as_str();
    if uri.len() > 300
        || !(uri.starts_with("spotify:track:")
            || uri.starts_with("local:")
            || uri.starts_with("library:"))
        || uri
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err(AppError::validation("History track URI is not valid."));
    }
    if track.title.trim().is_empty() || track.title.chars().count() > 300 {
        return Err(AppError::validation("History track title is not valid."));
    }
    if track.artists.len() > 32 || track.artists.iter().any(|a| a.name.chars().count() > 300) {
        return Err(AppError::validation("History track artists are not valid."));
    }
    if track.album.name.chars().count() > 300 {
        return Err(AppError::validation("History album name is not valid."));
    }
    if track.duration_ms > 86_400_000 {
        return Err(AppError::validation("History track duration is not valid."));
    }
    if let Some(cover) = &track.cover_url {
        if cover.len() > 1000 || !(cover.starts_with("https://") || cover.starts_with("http://")) {
            return Err(AppError::validation("History cover URL is not valid."));
        }
    }
    Ok(())
}

/// Normalize a client-supplied played_at to something plausible.
pub fn sane_played_at(value: i64, now: i64) -> i64 {
    if value <= 0 || value > now + 5 * 60 * 1000 {
        now
    } else {
        value
    }
}

#[derive(Debug, Deserialize)]
pub struct HistoryQuery {
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

pub async fn list(
    State(state): State<AppState>,
    auth: AuthDevice,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<HistoryPage>, AppError> {
    let limit = query.limit.unwrap_or(50).clamp(1, 100) as i64;
    let offset = query.offset.unwrap_or(0).min(1_000_000) as i64;
    let total_row = sqlx::query("SELECT COUNT(*) AS count FROM history WHERE account_id = ?")
        .bind(&auth.account_id)
        .fetch_one(state.db())
        .await?;
    let total: i64 = total_row.get("count");
    let rows = sqlx::query(
        "SELECT id, track_json, played_at, owner_device_id, owner_device_name FROM history WHERE account_id = ? ORDER BY played_at DESC, created_at DESC LIMIT ? OFFSET ?",
    )
    .bind(&auth.account_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(state.db())
    .await?;
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let track_json: String = row.get("track_json");
        let Ok(track) = serde_json::from_str::<Track>(&track_json) else {
            continue;
        };
        entries.push(HistoryEntry {
            id: row.get("id"),
            track,
            played_at: row.get("played_at"),
            owner_device_id: row.get("owner_device_id"),
            owner_device_name: row.get("owner_device_name"),
        });
    }
    Ok(Json(HistoryPage {
        entries,
        total: total.max(0) as u64,
    }))
}

pub async fn clear(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<StatusCode, AppError> {
    sqlx::query("DELETE FROM history WHERE account_id = ?")
        .bind(&auth.account_id)
        .execute(state.db())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Store a validated history entry (used by the WebSocket handler).
pub async fn store_history_entry(
    state: &AppState,
    account_id: &str,
    owner_device_id: &str,
    owner_device_name: &str,
    track: &Track,
    played_at: i64,
) -> Result<(String, i64), AppError> {
    let now = now_ms();
    let id = crate::db::new_id();
    let played_at = sane_played_at(played_at, now);
    let track_json = serde_json::to_string(track)?;
    sqlx::query(
        "INSERT INTO history (id, account_id, owner_device_id, owner_device_name, played_at, track_json, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(account_id)
    .bind(owner_device_id)
    .bind(owner_device_name)
    .bind(played_at)
    .bind(&track_json)
    .bind(now)
    .execute(state.db())
    .await?;
    // Keep history bounded per account (newest 5000 entries).
    sqlx::query(
        "DELETE FROM history WHERE account_id = ? AND id NOT IN (SELECT id FROM history WHERE account_id = ? ORDER BY played_at DESC, created_at DESC LIMIT 5000)",
    )
    .bind(account_id)
    .bind(account_id)
    .execute(state.db())
    .await?;
    Ok((id, played_at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use harmonia_protocol::{AlbumRef, ArtistRef};

    fn track(uri: &str, title: &str) -> Track {
        Track {
            id: "t".into(),
            uri: uri.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                id: "a".into(),
                name: "Aster".into(),
            }],
            album: AlbumRef {
                id: "al".into(),
                name: "Album".into(),
                cover_url: None,
            },
            cover_url: None,
            duration_ms: 1000,
            explicit: false,
            preview_url: None,
            is_playable: None,
        }
    }

    #[test]
    fn validates_track_fields() {
        assert!(validate_history_track(&track("spotify:track:t1", "Tide")).is_ok());
        assert!(validate_history_track(&track("local:abc", "Local")).is_ok());
        assert!(validate_history_track(&track("library:abc", "Server song")).is_ok());
        assert!(validate_history_track(&track("spotify:album:a1", "Wrong")).is_err());
        assert!(validate_history_track(&track("https://evil", "Wrong")).is_err());
        assert!(validate_history_track(&track("spotify:track:t1", &"x".repeat(301))).is_err());
    }

    #[test]
    fn clamps_bad_played_at() {
        let now = 1_000_000;
        assert_eq!(sane_played_at(0, now), now);
        assert_eq!(sane_played_at(now + 10_000_000, now), now);
        assert_eq!(sane_played_at(now - 5000, now), now - 5000);
    }
}
