//! Server music library: upload audio, stream it back and serve baked
//! visualiser data so the iPhone can draw visuals without a PC.
//!
//! Uploaded files live under `<library_dir>/<account_id>/<track_id>.<ext>`
//! with baked frames in `<track_id>.frames`. Only metadata is stored in
//! SQLite. Supported formats are the ones the iPhone can decode: MP3, M4A/MP4
//! (AAC/ALAC), WAV and FLAC.

use crate::auth::AuthDevice;
use crate::db::{new_id, now_ms};
use crate::error::AppError;
use crate::state::AppState;
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::StreamExt;
use harmonia_audio::{Analyzer, AnalyzerConfig, SpectrumFrame};
use harmonia_protocol::{
    LibraryTrack, LibraryTracksResponse, VISUALIZER_BAKED_FPS, VISUALIZER_BAKED_FRAME_BYTES,
    VISUALIZER_BAKED_HEADER_BYTES, VISUALIZER_BAKED_MAGIC, VISUALIZER_BAKED_MAX_DURATION_MS,
    VISUALIZER_BAKED_VERSION, VISUALIZER_BAND_COUNT, VISUALIZER_WAVE_COUNT,
};
use serde::Deserialize;
use sqlx::sqlite::SqliteRow;
use sqlx::Row;
use std::io::Write;
use std::path::PathBuf;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use tokio::io::AsyncWriteExt;

/// Largest accepted audio upload (40 MiB).
pub const MAX_AUDIO_UPLOAD_BYTES: usize = 40 * 1024 * 1024;
const ALLOWED_FORMATS: &[&str] = &["mp3", "m4a", "mp4", "wav", "flac"];

fn format_mime(format: &str) -> &'static str {
    match format {
        "mp3" => "audio/mpeg",
        "m4a" | "mp4" => "audio/mp4",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

#[derive(Debug, Deserialize)]
pub struct UploadQuery {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub filename: Option<String>,
}

fn clean_text(value: Option<&str>, max: usize) -> Result<String, AppError> {
    let trimmed = value.unwrap_or_default().trim();
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(AppError::validation("Text contains invalid characters."));
    }
    if trimmed.chars().count() > max {
        return Err(AppError::validation(format!(
            "Text can be at most {max} characters."
        )));
    }
    Ok(trimmed.to_string())
}

fn track_dir(state: &AppState, account_id: &str) -> PathBuf {
    state.config().library_dir.join(account_id)
}

fn audio_path(state: &AppState, account_id: &str, id: &str, format: &str) -> PathBuf {
    track_dir(state, account_id).join(format!("{id}.{format}"))
}

fn frames_path(state: &AppState, account_id: &str, id: &str) -> PathBuf {
    track_dir(state, account_id).join(format!("{id}.frames"))
}

fn row_to_track(row: &SqliteRow) -> LibraryTrack {
    let id: String = row.get("id");
    let duration_ms: i64 = row.get("duration_ms");
    let size_bytes: i64 = row.get("size_bytes");
    let sample_rate: i64 = row.get("sample_rate");
    let visualizer_fps: i64 = row.get("visualizer_fps");
    let visualizer_frames: i64 = row.get("visualizer_frames");
    LibraryTrack {
        uri: LibraryTrack::uri_for(&id),
        id,
        title: row.get("title"),
        artist: row.get("artist"),
        album: row.get("album"),
        duration_ms: duration_ms.max(0) as u64,
        size_bytes: size_bytes.max(0) as u64,
        format: row.get("format"),
        mime_type: row.get("mime_type"),
        sample_rate: sample_rate.max(0) as u32,
        visualizer_fps: visualizer_fps.max(0) as u32,
        visualizer_frames: visualizer_frames.max(0) as u32,
        created_at: row.get("created_at"),
        uploaded_by_device_name: row.get("uploaded_by_device_name"),
    }
}

const TRACK_COLUMNS: &str = "id, title, artist, album, format, mime_type, size_bytes, duration_ms, sample_rate, visualizer_fps, visualizer_frames, created_at, uploaded_by_device_name";

async fn load_track(
    state: &AppState,
    account_id: &str,
    id: &str,
) -> Result<SqliteRow, AppError> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(AppError::not_found("That song was not found."));
    }
    sqlx::query(&format!(
        "SELECT {TRACK_COLUMNS} FROM library_tracks WHERE id = ? AND account_id = ?"
    ))
    .bind(id)
    .bind(account_id)
    .fetch_optional(state.db())
    .await?
    .ok_or_else(|| AppError::not_found("That song was not found."))
}

// ---------------------------------------------------------------------------
// Baked visualiser encoding
// ---------------------------------------------------------------------------

fn quantize_unit(value: f32) -> u8 {
    if !value.is_finite() {
        return 0;
    }
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn push_quantized_frame(out: &mut Vec<u8>, frame: &SpectrumFrame) {
    for i in 0..VISUALIZER_BAND_COUNT {
        out.push(quantize_unit(frame.bands.get(i).copied().unwrap_or(0.0)));
    }
    for i in 0..VISUALIZER_WAVE_COUNT {
        let sample = frame.waveform.get(i).copied().unwrap_or(0.0);
        let quantized = if sample.is_finite() {
            (sample.clamp(-1.0, 1.0) * 127.0).round() as i8
        } else {
            0
        };
        out.push(quantized as u8);
    }
    out.push(quantize_unit(frame.rms));
    out.push(quantize_unit(frame.peak));
    out.push(quantize_unit(frame.energy));
    out.push(if frame.beat { 1 } else { 0 });
}

/// Feed decoded mono PCM into the shared analyser at a fixed 30 fps schedule
/// and collect quantised frames. The analyser is primed with one silent window
/// so the very first frame already covers real samples.
struct Baker {
    analyzer: Analyzer,
    rate: u32,
    channels: usize,
    step: usize,
    pending: Vec<f32>,
    frames: Vec<u8>,
    total_samples: u64,
    max_samples: u64,
}

impl Baker {
    fn new(rate: u32, channels: usize) -> Result<Self, String> {
        let mut analyzer = Analyzer::new(AnalyzerConfig::default())
            .map_err(|e| format!("analyser could not start: {e}"))?;
        let silence = vec![0.0f32; 2048];
        let _ = analyzer.process(&silence, rate);
        let step = (((rate as f64) / (VISUALIZER_BAKED_FPS as f64)).round() as usize).max(1);
        let max_samples = (rate as u64) * (VISUALIZER_BAKED_MAX_DURATION_MS as u64) / 1000;
        Ok(Self {
            analyzer,
            rate,
            channels,
            step,
            pending: Vec::with_capacity(step * 2),
            frames: Vec::new(),
            total_samples: 0,
            max_samples,
        })
    }

    fn push(&mut self, sample: f32) -> Result<(), String> {
        self.total_samples += 1;
        if self.total_samples > self.max_samples {
            return Err("Audio is longer than 60 minutes.".into());
        }
        self.pending.push(sample);
        while self.pending.len() >= self.step {
            let rest = self.pending.split_off(self.step);
            let chunk = std::mem::replace(&mut self.pending, rest);
            let frame = self.analyzer.process(&chunk, self.rate);
            push_quantized_frame(&mut self.frames, &frame);
        }
        Ok(())
    }

    fn finish(mut self) -> (Vec<u8>, u32, u32, u32) {
        if !self.pending.is_empty() {
            let mut chunk = std::mem::take(&mut self.pending);
            chunk.resize(self.step, 0.0);
            let frame = self.analyzer.process(&chunk, self.rate);
            push_quantized_frame(&mut self.frames, &frame);
        }
        let duration_ms = ((self.total_samples as u128 * 1000) / self.rate as u128)
            .min(u32::MAX as u128) as u32;
        let frames = (self.frames.len() / VISUALIZER_BAKED_FRAME_BYTES) as u32;
        (self.frames, duration_ms, frames, self.rate)
    }
}

struct BakedInfo {
    duration_ms: u32,
    sample_rate: u32,
    frames: u32,
}

fn bake_audio_file(audio: &PathBuf, format: &str, frames_dest: &PathBuf) -> Result<BakedInfo, String> {
    let file = std::fs::File::open(audio).map_err(|e| format!("cannot open upload: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension(format);
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| {
            "Could not read this audio file. Use MP3, M4A, WAV or FLAC.".to_string()
        })?;
    let mut demuxer = probed.format;
    let track = demuxer
        .default_track()
        .filter(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "This file has no playable audio track.".to_string())?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| {
            "This audio format is not supported. Use MP3, M4A, WAV or FLAC.".to_string()
        })?;

    let mut baker: Option<Baker> = None;
    loop {
        let packet = match demuxer.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => continue,
            Err(_) => break,
        };
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }
        let spec = *decoded.spec();
        let rate = spec.rate;
        let channels = spec.channels.count();
        if channels == 0 || !(8000..=192_000).contains(&rate) {
            continue;
        }
        if baker.is_none() {
            baker = Some(Baker::new(rate, channels)?);
        }
        let Some(active) = baker.as_mut() else {
            continue;
        };
        if active.rate != rate || active.channels != channels {
            continue;
        }
        let mut sample_buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        sample_buf.copy_interleaved_ref(decoded);
        let samples = sample_buf.samples();
        for frame in samples.chunks(channels) {
            let sum: f32 = frame.iter().copied().sum();
            active.push(sum / channels as f32)?;
        }
    }

    let Some(baker) = baker else {
        return Err("No audio was found in this file.".to_string());
    };
    let (body, duration_ms, frame_count, sample_rate) = baker.finish();
    if duration_ms > VISUALIZER_BAKED_MAX_DURATION_MS {
        return Err("Audio is longer than 60 minutes.".into());
    }
    let mut out = Vec::with_capacity(VISUALIZER_BAKED_HEADER_BYTES + body.len());
    out.extend_from_slice(&VISUALIZER_BAKED_MAGIC);
    out.push(VISUALIZER_BAKED_VERSION);
    out.push(VISUALIZER_BAKED_FPS);
    out.push(VISUALIZER_BAND_COUNT as u8);
    out.push(VISUALIZER_WAVE_COUNT as u8);
    out.extend_from_slice(&frame_count.to_le_bytes());
    out.extend_from_slice(&duration_ms.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&body);
    let mut file = std::fs::File::create(frames_dest).map_err(|e| format!("cannot save visuals: {e}"))?;
    file.write_all(&out)
        .map_err(|e| format!("cannot save visuals: {e}"))?;
    Ok(BakedInfo {
        duration_ms,
        sample_rate,
        frames: frame_count,
    })
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// `GET /v1/library/tracks` — list uploaded songs for this account.
pub async fn list(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<Json<LibraryTracksResponse>, AppError> {
    let rows = sqlx::query(&format!(
        "SELECT {TRACK_COLUMNS} FROM library_tracks WHERE account_id = ? ORDER BY created_at DESC"
    ))
    .bind(&auth.account_id)
    .fetch_all(state.db())
    .await?;
    let tracks: Vec<LibraryTrack> = rows.iter().map(row_to_track).collect();
    let total = tracks.len() as u32;
    Ok(Json(LibraryTracksResponse { tracks, total }))
}

/// `POST /v1/library/tracks?title=..&artist=..&album=..&filename=..` with the
/// raw audio file as the request body. Streams to disk, decodes and bakes the
/// visualiser data, then stores metadata.
pub async fn upload(
    State(state): State<AppState>,
    auth: AuthDevice,
    Query(query): Query<UploadQuery>,
    body: Body,
) -> Result<impl IntoResponse, AppError> {
    let filename = clean_text(query.filename.as_deref(), 200)?;
    let ext = std::path::Path::new(&filename)
        .extension()
        .and_then(|value| value.to_str())
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_FORMATS.contains(&ext.as_str()) {
        return Err(AppError::validation(
            "Upload an MP3, M4A, WAV or FLAC file.",
        ));
    }
    let fallback_title = std::path::Path::new(&filename)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("Untitled")
        .trim()
        .to_string();
    let raw_title = clean_text(query.title.as_deref(), 300)?;
    let title = if raw_title.is_empty() {
        let cleaned = clean_text(Some(&fallback_title), 300)?;
        if cleaned.is_empty() {
            "Untitled".to_string()
        } else {
            cleaned
        }
    } else {
        raw_title
    };
    let artist = clean_text(query.artist.as_deref(), 300)?;
    let album = clean_text(query.album.as_deref(), 300)?;

    let dir = track_dir(&state, &auth.account_id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::internal(format!("library dir: {e}")))?;
    let id = new_id();
    let temp_path = dir.join(format!("{id}.upload"));
    let mut file = tokio::fs::File::create(&temp_path)
        .await
        .map_err(|e| AppError::internal(format!("upload file: {e}")))?;
    let mut stream = body.into_data_stream();
    let mut size: usize = 0;
    loop {
        match stream.next().await {
            Some(Ok(chunk)) => {
                size += chunk.len();
                if size > MAX_AUDIO_UPLOAD_BYTES {
                    drop(file);
                    let _ = tokio::fs::remove_file(&temp_path).await;
                    return Err(AppError::new(
                        StatusCode::PAYLOAD_TOO_LARGE,
                        "too_large",
                        format!(
                            "Audio files can be at most {} MB.",
                            MAX_AUDIO_UPLOAD_BYTES / (1024 * 1024)
                        ),
                    ));
                }
                file.write_all(&chunk)
                    .await
                    .map_err(|e| AppError::internal(format!("upload write: {e}")))?;
            }
            Some(Err(_)) => {
                drop(file);
                let _ = tokio::fs::remove_file(&temp_path).await;
                return Err(AppError::bad_request("The upload was interrupted."));
            }
            None => break,
        }
    }
    file.flush()
        .await
        .map_err(|e| AppError::internal(format!("upload flush: {e}")))?;
    drop(file);
    if size == 0 {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(AppError::validation("The uploaded file is empty."));
    }

    let audio_dest = audio_path(&state, &auth.account_id, &id, &ext);
    let frames_dest = frames_path(&state, &auth.account_id, &id);
    if let Err(err) = tokio::fs::rename(&temp_path, &audio_dest).await {
        let _ = tokio::fs::remove_file(&temp_path).await;
        return Err(AppError::internal(format!("upload move: {err}")));
    }
    let audio_for_bake = audio_dest.clone();
    let format_for_bake = ext.clone();
    let frames_for_bake = frames_dest.clone();
    let baked = tokio::task::spawn_blocking(move || {
        bake_audio_file(&audio_for_bake, &format_for_bake, &frames_for_bake)
    })
    .await
    .map_err(|e| AppError::internal(format!("bake task: {e}")))?;
    let baked = match baked {
        Ok(info) => info,
        Err(message) => {
            let _ = tokio::fs::remove_file(&audio_dest).await;
            let _ = tokio::fs::remove_file(&frames_dest).await;
            return Err(AppError::validation(message));
        }
    };

    let now = now_ms();
    let created = LibraryTrack {
        id: id.clone(),
        uri: LibraryTrack::uri_for(&id),
        title,
        artist,
        album,
        duration_ms: baked.duration_ms as u64,
        size_bytes: size as u64,
        format: ext.clone(),
        mime_type: format_mime(&ext).to_string(),
        sample_rate: baked.sample_rate,
        visualizer_fps: VISUALIZER_BAKED_FPS as u32,
        visualizer_frames: baked.frames,
        created_at: now,
        uploaded_by_device_name: Some(auth.device_name.clone()),
    };
    if let Err(err) = sqlx::query(
        "INSERT INTO library_tracks (id, account_id, title, artist, album, file_name, format, mime_type, size_bytes, duration_ms, sample_rate, visualizer_fps, visualizer_frames, uploaded_by_device_id, uploaded_by_device_name, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&created.id)
    .bind(&auth.account_id)
    .bind(&created.title)
    .bind(&created.artist)
    .bind(&created.album)
    .bind(&filename)
    .bind(&created.format)
    .bind(&created.mime_type)
    .bind(created.size_bytes as i64)
    .bind(created.duration_ms as i64)
    .bind(created.sample_rate as i64)
    .bind(created.visualizer_fps as i64)
    .bind(created.visualizer_frames as i64)
    .bind(&auth.device_id)
    .bind(&auth.device_name)
    .bind(created.created_at)
    .execute(state.db())
    .await
    {
        let _ = tokio::fs::remove_file(&audio_dest).await;
        let _ = tokio::fs::remove_file(&frames_dest).await;
        return Err(err.into());
    }
    Ok((StatusCode::CREATED, Json(created)))
}

/// `DELETE /v1/library/tracks/{id}` — delete a song, its audio and visuals.
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let row = load_track(&state, &auth.account_id, &id).await?;
    let format: String = row.get("format");
    let _ = tokio::fs::remove_file(audio_path(&state, &auth.account_id, &id, &format)).await;
    let _ = tokio::fs::remove_file(frames_path(&state, &auth.account_id, &id)).await;
    sqlx::query("DELETE FROM library_tracks WHERE id = ? AND account_id = ?")
        .bind(&id)
        .bind(&auth.account_id)
        .execute(state.db())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Parse a single HTTP byte range (`bytes=start-end`, `bytes=start-`,
/// `bytes=-suffix`). Returns inclusive `(start, end)` clamped to `total`.
pub fn parse_range(value: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = value.trim().strip_prefix("bytes=")?.trim();
    if spec.contains(',') {
        return None;
    }
    let (raw_start, raw_end) = spec.split_once('-')?;
    let start_text = raw_start.trim();
    let end_text = raw_end.trim();
    if start_text.is_empty() {
        let suffix: u64 = end_text.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total.saturating_sub(suffix);
        Some((start, total - 1))
    } else {
        let start: u64 = start_text.parse().ok()?;
        if start >= total {
            return None;
        }
        let end = if end_text.is_empty() {
            total - 1
        } else {
            end_text.parse::<u64>().ok()?.min(total - 1)
        };
        if end < start {
            return None;
        }
        Some((start, end))
    }
}

fn audio_response(
    bytes: Bytes,
    mime: &str,
    range_header: Option<&str>,
) -> Result<Response, AppError> {
    let total = bytes.len() as u64;
    if let Some(value) = range_header {
        let Some((start, end)) = parse_range(value, total) else {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                .header(header::ACCEPT_RANGES, "bytes")
                .body(Body::empty())
                .map_err(|e| AppError::internal(format!("range response: {e}")));
        };
        let slice = bytes.slice(start as usize..=end as usize);
        let length = slice.len();
        return Response::builder()
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(
                header::CONTENT_RANGE,
                format!("bytes {start}-{end}/{total}"),
            )
            .header(header::CONTENT_LENGTH, length)
            .body(Body::from(slice))
            .map_err(|e| AppError::internal(format!("range response: {e}")));
    }
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total)
        .body(Body::from(bytes))
        .map_err(|e| AppError::internal(format!("audio response: {e}")))
}

/// `GET /v1/library/tracks/{id}/audio` — stream the audio file (Range aware).
pub async fn audio(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let row = load_track(&state, &auth.account_id, &id).await?;
    let format: String = row.get("format");
    let mime: String = row.get("mime_type");
    let path = audio_path(&state, &auth.account_id, &id, &format);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| AppError::not_found("The audio file is missing."))?;
    let range = headers
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());
    audio_response(Bytes::from(bytes), &mime, range)
}

/// `GET /v1/library/tracks/{id}/visualizer` — baked visualiser frames.
pub async fn visualizer(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(id): Path<String>,
) -> Result<Response, AppError> {
    load_track(&state, &auth.account_id, &id).await?;
    let path = frames_path(&state, &auth.account_id, &id);
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| AppError::not_found("Visualiser data is missing."))?;
    let mut response = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, bytes.len())
        .header(header::CACHE_CONTROL, "private, max-age=3600")
        .body(Body::from(bytes))
        .map_err(|e| AppError::internal(format!("visualizer response: {e}")))?;
    response.headers_mut().insert(
        header::HeaderName::from_static("x-harmonia-visualizer"),
        HeaderValue::from_static("baked-v1"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_parser_handles_forms() {
        assert_eq!(parse_range("bytes=0-3", 100), Some((0, 3)));
        assert_eq!(parse_range("bytes=10-", 100), Some((10, 99)));
        assert_eq!(parse_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=90-200", 100), Some((90, 99)));
        assert_eq!(parse_range("bytes=100-", 100), None);
        assert_eq!(parse_range("bytes=5-2", 100), None);
        assert_eq!(parse_range("bytes=0-1,4-5", 100), None);
        assert_eq!(parse_range("items=0-1", 100), None);
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn quantize_clamps_and_handles_nan() {
        assert_eq!(quantize_unit(0.0), 0);
        assert_eq!(quantize_unit(1.0), 255);
        assert_eq!(quantize_unit(2.0), 255);
        assert_eq!(quantize_unit(-1.0), 0);
        assert_eq!(quantize_unit(f32::NAN), 0);
    }
}
