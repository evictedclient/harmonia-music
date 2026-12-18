//! Lyrics lookup via LRCLIB (<https://lrclib.net>), which needs no API key.
//!
//! The desktop webview cannot call LRCLIB directly because the CSP only allows
//! IPC connections, so the host performs the request with a descriptive
//! User-Agent (as LRCLIB asks), parses synced LRC timestamps and returns a
//! normalised result for the UI.

use crate::error::BridgeError;
use crate::state::HostState;
use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const LRCLIB_BASE: &str = "https://lrclib.net/api";
const LRCLIB_UA: &str = concat!(
    "Harmonia/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/evictedclient/harmonia-music)"
);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

/// One synced lyric line. `time_ms` is when the line starts.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: i64,
    pub text: String,
}

/// Result returned to the UI. `status` is one of `synced`, `plain`,
/// `instrumental` or `not_found`.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LyricsResult {
    pub status: String,
    pub synced_lines: Vec<LyricLine>,
    pub plain_lyrics: Option<String>,
    pub instrumental: bool,
    pub source: String,
    pub matched_track: Option<String>,
    pub matched_artist: Option<String>,
}

impl LyricsResult {
    fn not_found() -> Self {
        Self {
            status: "not_found".into(),
            synced_lines: Vec::new(),
            plain_lyrics: None,
            instrumental: false,
            source: "LRCLIB".into(),
            matched_track: None,
            matched_artist: None,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibTrack {
    #[serde(default)]
    track_name: Option<String>,
    #[serde(default)]
    artist_name: Option<String>,
    #[serde(default)]
    duration: Option<f64>,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    synced_lyrics: Option<String>,
}

impl LrcLibTrack {
    fn has_lyrics(&self) -> bool {
        let synced = self
            .synced_lyrics
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let plain = self
            .plain_lyrics
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        synced || plain
    }
}

fn clean(value: &str, label: &str, max: usize) -> Result<String, BridgeError> {
    let trimmed = value.trim();
    if trimmed.chars().count() > max {
        return Err(BridgeError::validation(format!(
            "That {label} is too long to look up lyrics."
        )));
    }
    if trimmed.chars().any(|c| c == '\0' || c == '\n' || c == '\r') {
        return Err(BridgeError::validation(format!(
            "That {label} is not valid for a lyrics lookup."
        )));
    }
    Ok(trimmed.to_string())
}

fn request_error(err: reqwest::Error) -> BridgeError {
    let timed_out = err.is_timeout();
    tracing::warn!(error = %err.without_url(), "LRCLIB request failed");
    let message = if timed_out {
        "LRCLIB took too long to answer. Try again."
    } else {
        "Could not reach LRCLIB. Check your connection and try again."
    };
    BridgeError::new("lyrics_unavailable", message)
}

fn rate_limited(response: &reqwest::Response) -> BridgeError {
    let retry = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let message = match retry {
        Some(secs) if secs > 0 => {
            format!("LRCLIB is busy right now. Try again in {secs} seconds.")
        }
        _ => "LRCLIB is busy right now. Try again in a moment.".to_string(),
    };
    BridgeError::new("lyrics_rate_limited", message)
}

fn service_error(status: StatusCode) -> BridgeError {
    tracing::warn!(%status, "LRCLIB returned an unexpected status");
    BridgeError::new(
        "lyrics_unavailable",
        "LRCLIB could not answer that request. Try again.",
    )
}

fn base_request(
    client: &Client,
    url: String,
    params: &[(&str, String)],
) -> reqwest::RequestBuilder {
    client
        .get(url)
        .header(USER_AGENT, LRCLIB_UA)
        .header(ACCEPT, "application/json")
        .query(params)
        .timeout(REQUEST_TIMEOUT)
}

fn to_result(track: LrcLibTrack) -> LyricsResult {
    let synced_lines = parse_lrc(track.synced_lyrics.as_deref().unwrap_or(""));
    let plain = track
        .plain_lyrics
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    let status = if !synced_lines.is_empty() {
        "synced"
    } else if plain.is_some() {
        "plain"
    } else if track.instrumental {
        "instrumental"
    } else {
        "not_found"
    };
    LyricsResult {
        status: status.into(),
        synced_lines,
        plain_lyrics: plain,
        instrumental: track.instrumental,
        source: "LRCLIB".into(),
        matched_track: track.track_name.filter(|s| !s.trim().is_empty()),
        matched_artist: track.artist_name.filter(|s| !s.trim().is_empty()),
    }
}

/// Pick the closest search result that still looks like the same recording.
/// A result more than 5 seconds away from the track duration is rejected so a
/// live version or cover cannot replace the studio lyrics.
fn pick_best(candidates: Vec<LrcLibTrack>, duration_secs: i64) -> Option<LrcLibTrack> {
    let target = duration_secs as f64;
    let mut pool: Vec<LrcLibTrack> = candidates
        .into_iter()
        .filter(|c| match c.duration {
            Some(d) if target > 0.0 => (d - target).abs() <= 5.0,
            None if target > 0.0 => false,
            _ => true,
        })
        .collect();
    if pool.is_empty() {
        return None;
    }
    pool.sort_by_key(|c| {
        let diff = c
            .duration
            .map(|d| {
                if target > 0.0 {
                    (d - target).abs()
                } else {
                    0.0
                }
            })
            .unwrap_or(0.0);
        let rank = if c.has_lyrics() {
            0
        } else if c.instrumental {
            1
        } else {
            2
        };
        (rank, (diff * 10.0).round() as i64)
    });
    pool.into_iter().next()
}

/// Fetch lyrics for one track from LRCLIB. Tries the exact `/api/get` match
/// first (with duration), then falls back to `/api/search` and picks the
/// closest result.
pub async fn fetch(
    state: &HostState,
    track_name: &str,
    artist_name: &str,
    album_name: &str,
    duration_ms: i64,
) -> Result<LyricsResult, BridgeError> {
    let track_name = clean(track_name, "song title", 200)?;
    let artist_name = clean(artist_name, "artist name", 200)?;
    let album_name = clean(album_name, "album name", 200)?;
    if track_name.is_empty() {
        return Err(BridgeError::validation(
            "This song has no title to look up.",
        ));
    }
    let duration_secs = if duration_ms > 0 {
        ((duration_ms as f64) / 1000.0).round() as i64
    } else {
        0
    };

    // 1. Exact lookup (track, artist, album, duration).
    let mut get_params: Vec<(&str, String)> = vec![
        ("track_name", track_name.clone()),
        ("artist_name", artist_name.clone()),
    ];
    if !album_name.is_empty() {
        get_params.push(("album_name", album_name.clone()));
    }
    if duration_secs > 0 {
        get_params.push(("duration", duration_secs.to_string()));
    }
    let response = base_request(&state.http, format!("{LRCLIB_BASE}/get"), &get_params)
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(rate_limited(&response));
    }
    if status.is_success() {
        let track: LrcLibTrack = response.json().await.map_err(request_error)?;
        let result = to_result(track);
        if result.status != "not_found" {
            return Ok(result);
        }
    } else if status == StatusCode::NOT_FOUND {
        // Fall through to the search endpoint.
    } else {
        return Err(service_error(status));
    }

    // 2. Search fallback for slight metadata or duration mismatches.
    let mut search_params: Vec<(&str, String)> = vec![
        ("track_name", track_name.clone()),
        ("artist_name", artist_name.clone()),
    ];
    if !album_name.is_empty() {
        search_params.push(("album_name", album_name));
    }
    let response = base_request(&state.http, format!("{LRCLIB_BASE}/search"), &search_params)
        .send()
        .await
        .map_err(request_error)?;
    let status = response.status();
    if status == StatusCode::TOO_MANY_REQUESTS {
        return Err(rate_limited(&response));
    }
    if !status.is_success() {
        return Err(service_error(status));
    }
    let candidates: Vec<LrcLibTrack> = response.json().await.map_err(request_error)?;
    Ok(pick_best(candidates, duration_secs)
        .map(to_result)
        .unwrap_or_else(LyricsResult::not_found))
}

/// Parse an LRC document into sorted, non-empty synced lines. Handles
/// `[mm:ss.xx]`, `[mm:ss.xxx]`, `[mm:ss]` and `[hh:mm:ss.xx]` timestamps,
/// multiple timestamps per line, metadata tags and enhanced word tags.
pub fn parse_lrc(input: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = Vec::new();
    for raw in input.lines() {
        let mut rest = raw.trim();
        let mut times: Vec<i64> = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some(end) = after.find(']') else {
                break;
            };
            let tag = &after[..end];
            let Some(ms) = parse_time_tag(tag) else {
                break;
            };
            times.push(ms);
            rest = after[end + 1..].trim_start();
        }
        if times.is_empty() {
            continue;
        }
        let cleaned = strip_word_tags(rest);
        let text = cleaned.trim();
        if text.is_empty() {
            continue;
        }
        for time_ms in times {
            lines.push(LyricLine {
                time_ms,
                text: text.to_string(),
            });
        }
    }
    lines.sort_by_key(|line| line.time_ms);
    lines
}

fn parse_time_tag(tag: &str) -> Option<i64> {
    let parts: Vec<&str> = tag.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let mut total_seconds: i64 = 0;
    for part in &parts[..parts.len() - 1] {
        if part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let value: i64 = part.parse().ok()?;
        total_seconds = total_seconds.checked_add(value)?.checked_mul(60)?;
    }
    let seconds_part = *parts.last()?;
    let (whole, frac) = match seconds_part.split_once('.') {
        Some((whole, frac)) => (whole, frac),
        None => (seconds_part, ""),
    };
    if whole.is_empty() || !whole.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if !frac.is_empty() && !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let seconds: i64 = whole.parse().ok()?;
    let millis: i64 = if frac.is_empty() {
        0
    } else {
        let mut digits: String = frac.chars().take(3).collect();
        while digits.len() < 3 {
            digits.push('0');
        }
        digits.parse().ok()?
    };
    total_seconds
        .checked_mul(1000)?
        .checked_add(seconds.checked_mul(1000)?.checked_add(millis)?)
}

/// Drop enhanced LRC word tags such as `<00:12.34>` while keeping ordinary
/// angle-bracketed text.
fn strip_word_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '<' {
            out.push(c);
            continue;
        }
        let mut probe = String::new();
        let mut closed = false;
        while let Some(&next) = chars.peek() {
            if next == '>' {
                chars.next();
                closed = true;
                break;
            }
            if probe.len() > 16 {
                break;
            }
            probe.push(next);
            chars.next();
        }
        let is_word_tag =
            probe.chars().next().is_some_and(|ch| ch.is_ascii_digit()) && probe.contains(':');
        if closed && is_word_tag {
            continue;
        }
        out.push('<');
        out.push_str(&probe);
        if closed {
            out.push('>');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_synced_lines_and_metadata() {
        let lrc = "[ar:Queen]\n[ti:Test]\n[00:18.83]First line \n[00:22.8]Second line\n[01:02.345]Third line\n[00:05.00]Early line\n";
        let lines = parse_lrc(lrc);
        assert_eq!(
            lines,
            vec![
                LyricLine {
                    time_ms: 5_000,
                    text: "Early line".into()
                },
                LyricLine {
                    time_ms: 18_830,
                    text: "First line".into()
                },
                LyricLine {
                    time_ms: 22_800,
                    text: "Second line".into()
                },
                LyricLine {
                    time_ms: 62_345,
                    text: "Third line".into()
                },
            ]
        );
    }

    #[test]
    fn parses_multiple_timestamps_hours_and_word_tags() {
        let lrc = "[00:10.00][00:20.50]Chorus\n[1:02:03.25]Long song\n[00:30.00]<00:30.10>Hello <00:30.60>world\n[00:40.00]\n";
        let lines = parse_lrc(lrc);
        assert_eq!(
            lines,
            vec![
                LyricLine {
                    time_ms: 10_000,
                    text: "Chorus".into()
                },
                LyricLine {
                    time_ms: 20_500,
                    text: "Chorus".into()
                },
                LyricLine {
                    time_ms: 30_000,
                    text: "Hello world".into()
                },
                LyricLine {
                    time_ms: 3_723_250,
                    text: "Long song".into()
                },
            ]
        );
    }

    #[test]
    fn rejects_bad_timestamps_without_panicking() {
        assert_eq!(parse_time_tag(""), None);
        assert_eq!(parse_time_tag("ar:Someone"), None);
        assert_eq!(parse_time_tag("00:ab.cd"), None);
        assert_eq!(parse_time_tag("00:12.34.56"), None);
        assert_eq!(parse_lrc("no timestamps here"), Vec::new());
    }

    #[test]
    fn deserializes_lrclib_track_shape() {
        let raw = json!({
            "id": 1,
            "trackName": "Song",
            "artistName": "Artist",
            "albumName": "Album",
            "duration": 214.0,
            "instrumental": false,
            "plainLyrics": "Hello\nWorld",
            "syncedLyrics": "[00:01.00]Hello\n[00:02.50]World"
        });
        let track: LrcLibTrack = serde_json::from_value(raw).unwrap();
        let result = to_result(track);
        assert_eq!(result.status, "synced");
        assert_eq!(result.synced_lines.len(), 2);
        assert_eq!(result.matched_track.as_deref(), Some("Song"));
        assert_eq!(result.plain_lyrics.as_deref(), Some("Hello\nWorld"));
        assert_eq!(result.source, "LRCLIB");
    }

    #[test]
    fn status_prefers_synced_then_plain_then_instrumental() {
        let synced = LrcLibTrack {
            synced_lyrics: Some("[00:01.00]Hi".into()),
            plain_lyrics: Some("Hi".into()),
            ..Default::default()
        };
        assert_eq!(to_result(synced).status, "synced");
        let plain = LrcLibTrack {
            plain_lyrics: Some("Just words".into()),
            instrumental: true,
            ..Default::default()
        };
        assert_eq!(to_result(plain).status, "plain");
        let instrumental = LrcLibTrack {
            instrumental: true,
            ..Default::default()
        };
        assert_eq!(to_result(instrumental).status, "instrumental");
        let empty = LrcLibTrack {
            instrumental: false,
            ..Default::default()
        };
        assert_eq!(to_result(empty).status, "not_found");
    }

    #[test]
    fn pick_best_uses_closest_duration_and_prefers_lyrics() {
        let candidates = vec![
            LrcLibTrack {
                track_name: Some("Far live".into()),
                duration: Some(260.0),
                plain_lyrics: Some("Live words".into()),
                ..Default::default()
            },
            LrcLibTrack {
                track_name: Some("Studio".into()),
                duration: Some(213.5),
                synced_lyrics: Some("[00:01.00]Studio".into()),
                ..Default::default()
            },
            LrcLibTrack {
                track_name: Some("Instrumental".into()),
                duration: Some(213.0),
                instrumental: true,
                ..Default::default()
            },
        ];
        let best = pick_best(candidates, 214).unwrap();
        assert_eq!(best.track_name.as_deref(), Some("Studio"));
        assert!(pick_best(Vec::new(), 214).is_none());
        let far = vec![LrcLibTrack {
            duration: Some(300.0),
            plain_lyrics: Some("Other song".into()),
            ..Default::default()
        }];
        assert!(pick_best(far, 214).is_none());
        let missing_duration = vec![
            LrcLibTrack {
                track_name: Some("Unknown length".into()),
                synced_lyrics: Some("[00:01.00]Words".into()),
                ..Default::default()
            },
            LrcLibTrack {
                track_name: Some("Studio".into()),
                duration: Some(213.5),
                synced_lyrics: Some("[00:01.00]Studio".into()),
                ..Default::default()
            },
        ];
        let best = pick_best(missing_duration, 214).unwrap();
        assert_eq!(best.track_name.as_deref(), Some("Studio"));
        let only_unknown = vec![LrcLibTrack {
            track_name: Some("Unknown length".into()),
            synced_lyrics: Some("[00:01.00]Words".into()),
            ..Default::default()
        }];
        assert!(pick_best(only_unknown, 214).is_none());
    }
}
