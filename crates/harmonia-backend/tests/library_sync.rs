//! Integration tests for the server music library (upload, range streaming,
//! baked visualiser data) and sync mode / playback-device selection.

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use futures_util::{SinkExt, StreamExt};
use harmonia_backend::config::Config;
use harmonia_backend::{build_router, db, init_state, state::AppState};
use harmonia_protocol::{
    ClientMessage, LibraryTrack, Platform, PlaybackSnapshot, PlaybackStatus, PlayerCommand,
    ServerMessage, TokenPair, VisualizerFrame, VISUALIZER_BAKED_FPS, VISUALIZER_BAKED_MAGIC,
    VISUALIZER_BAND_COUNT, VISUALIZER_WAVE_COUNT,
};
use serde_json::json;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tower::ServiceExt;

struct TestCtx {
    state: AppState,
    router: axum::Router,
}

async fn setup() -> TestCtx {
    let mut config = Config::for_tests("sqlite::memory:");
    config.spotify_client_id = None;
    config.spotify_client_secret = None;
    config.master_key = None;
    let state = init_state(config).await.unwrap();
    let router = build_router(state.clone());
    TestCtx { state, router }
}

async fn create_account(ctx: &TestCtx) -> String {
    let account_id = db::new_id();
    let now = db::now_ms();
    sqlx::query(
        "INSERT INTO accounts (id, display_name, created_at, updated_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&account_id)
    .bind("Listener")
    .bind(now)
    .bind(now)
    .execute(ctx.state.db())
    .await
    .unwrap();
    account_id
}

async fn create_device(
    ctx: &TestCtx,
    account_id: &str,
    name: &str,
    platform: Platform,
) -> TokenPair {
    let mut conn = ctx.state.db().acquire().await.unwrap();
    db::create_device_with_tokens(&mut conn, account_id, name, platform, db::now_ms())
        .await
        .unwrap()
}

async fn call(
    ctx: &TestCtx,
    method: Method,
    path: &str,
    token: Option<&str>,
    content_type: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    if let Some(content_type) = content_type {
        builder = builder.header("content-type", content_type);
    }
    for (name, value) in extra_headers {
        builder = builder.header(*name, *value);
    }
    let response = ctx
        .router
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    (status, headers, bytes)
}

fn wav_tone(seconds: u32) -> Vec<u8> {
    let rate = 48_000u32;
    let samples = rate * seconds;
    let data_len = samples * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for index in 0..samples {
        let t = index as f32 / rate as f32;
        let value = ((t * 440.0 * std::f32::consts::TAU).sin() * 0.6 * i16::MAX as f32) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

#[tokio::test]
async fn library_upload_streams_audio_visualizer_and_delete() {
    let ctx = setup().await;
    let account_id = create_account(&ctx).await;
    let desktop = create_device(&ctx, &account_id, "Studio PC", Platform::Windows).await;
    let other_account = create_account(&ctx).await;
    let other = create_device(&ctx, &other_account, "Other PC", Platform::Windows).await;

    // Empty library at first.
    let (status, _, body) = call(
        &ctx,
        Method::GET,
        "/v1/library/tracks",
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let empty: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(empty["total"], 0);

    // Unauthorized access is rejected.
    let (status, _, _) = call(
        &ctx,
        Method::GET,
        "/v1/library/tracks",
        None,
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Upload a 2-second 440 Hz WAV tone.
    let wav = wav_tone(2);
    let (status, _, body) = call(
        &ctx,
        Method::POST,
        "/v1/library/tracks?title=Tide%20Tone&artist=Aster&album=Harbour&filename=tide.wav",
        Some(&desktop.access_token),
        Some("application/octet-stream"),
        &[],
        wav.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{}", String::from_utf8_lossy(&body));
    let track: LibraryTrack = serde_json::from_slice(&body).unwrap();
    assert_eq!(track.uri, format!("library:{}", track.id));
    assert_eq!(track.title, "Tide Tone");
    assert_eq!(track.artist, "Aster");
    assert_eq!(track.album, "Harbour");
    assert_eq!(track.format, "wav");
    assert_eq!(track.mime_type, "audio/wav");
    assert_eq!(track.sample_rate, 48_000);
    assert_eq!(track.size_bytes, wav.len() as u64);
    assert!((1_950..=2_050).contains(&track.duration_ms), "duration {}", track.duration_ms);
    assert_eq!(track.visualizer_fps, VISUALIZER_BAKED_FPS as u32);
    assert!((58..=62).contains(&track.visualizer_frames), "frames {}", track.visualizer_frames);

    // List contains the uploaded song with the same metadata.
    let (status, _, body) = call(
        &ctx,
        Method::GET,
        "/v1/library/tracks",
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(list["total"], 1);
    assert_eq!(list["tracks"][0]["id"], track.id.as_str());

    // Full audio download returns the exact bytes.
    let audio_path = format!("/v1/library/tracks/{}/audio", track.id);
    let (status, headers, body) = call(
        &ctx,
        Method::GET,
        &audio_path,
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("content-type").unwrap(), "audio/wav");
    assert_eq!(headers.get("accept-ranges").unwrap(), "bytes");
    assert_eq!(body, wav);

    // Range requests return 206 with the requested slice.
    let (status, headers, body) = call(
        &ctx,
        Method::GET,
        &audio_path,
        Some(&desktop.access_token),
        None,
        &[("range", "bytes=0-3")],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, b"RIFF");
    assert_eq!(
        headers.get("content-range").unwrap().to_str().unwrap(),
        format!("bytes 0-3/{}", wav.len())
    );
    let (status, headers, body) = call(
        &ctx,
        Method::GET,
        &audio_path,
        Some(&desktop.access_token),
        None,
        &[("range", "bytes=4-")],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body, wav[4..]);
    assert_eq!(
        headers.get("content-length").unwrap().to_str().unwrap(),
        (wav.len() - 4).to_string()
    );

    // Out-of-range requests get 416 with the total length.
    let (status, headers, _) = call(
        &ctx,
        Method::GET,
        &audio_path,
        Some(&desktop.access_token),
        None,
        &[("range", "bytes=999999999-")],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        headers.get("content-range").unwrap().to_str().unwrap(),
        format!("bytes */{}", wav.len())
    );

    // Baked visualiser data: valid header, frame count and non-silent frames.
    let vis_path = format!("/v1/library/tracks/{}/visualizer", track.id);
    let (status, headers, body) = call(
        &ctx,
        Method::GET,
        &vis_path,
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("content-type").unwrap(), "application/octet-stream");
    assert_eq!(&body[0..4], VISUALIZER_BAKED_MAGIC);
    assert_eq!(body[4], 1, "format version");
    assert_eq!(body[5], VISUALIZER_BAKED_FPS);
    assert_eq!(body[6] as usize, VISUALIZER_BAND_COUNT);
    assert_eq!(body[7] as usize, VISUALIZER_WAVE_COUNT);
    let frames = u32::from_le_bytes(body[8..12].try_into().unwrap());
    let duration_ms = u32::from_le_bytes(body[12..16].try_into().unwrap());
    let sample_rate = u32::from_le_bytes(body[16..20].try_into().unwrap());
    assert_eq!(frames, track.visualizer_frames);
    assert!((1_950..=2_050).contains(&duration_ms));
    assert_eq!(sample_rate, 48_000);
    assert_eq!(body.len(), 20 + frames as usize * 196);
    // Frame 20 (about 0.7 s in) should carry tone energy in bands and waveform.
    let frame_offset = 20 + 20 * 196;
    let bands = &body[frame_offset..frame_offset + 64];
    let waveform = &body[frame_offset + 64..frame_offset + 192];
    let peak_band = *bands.iter().max().unwrap();
    assert!(peak_band > 30, "tone should light bands (max {peak_band})");
    assert!(bands.iter().any(|value| *value > 20));
    assert!(waveform.iter().any(|value| (*value as i8).unsigned_abs() > 10));
    // The beat flag byte is either 0 or 1.
    assert!(body[frame_offset + 195] <= 1);

    // Another account cannot see, stream, visualize or delete this song.
    let (status, _, _) = call(
        &ctx,
        Method::GET,
        &audio_path,
        Some(&other.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(
        &ctx,
        Method::GET,
        &vis_path,
        Some(&other.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = call(
        &ctx,
        Method::DELETE,
        &format!("/v1/library/tracks/{}", track.id),
        Some(&other.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, _, body) = call(
        &ctx,
        Method::GET,
        "/v1/library/tracks",
        Some(&other.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    let list: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(list["total"], 0);

    // Unsupported or empty uploads are rejected without leaving files behind.
    let (status, _, body) = call(
        &ctx,
        Method::POST,
        "/v1/library/tracks?filename=notes.txt",
        Some(&desktop.access_token),
        Some("application/octet-stream"),
        &[],
        b"hello".to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let err: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(err["error"]["code"], "validation_error");
    let (status, _, _) = call(
        &ctx,
        Method::POST,
        "/v1/library/tracks?filename=empty.wav",
        Some(&desktop.access_token),
        Some("application/octet-stream"),
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _, _) = call(
        &ctx,
        Method::POST,
        "/v1/library/tracks?filename=broken.mp3",
        Some(&desktop.access_token),
        Some("application/octet-stream"),
        &[],
        b"not really audio data at all".to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, _, body) = call(
        &ctx,
        Method::GET,
        "/v1/library/tracks",
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    let list: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(list["total"], 1, "failed uploads must not add rows");

    // Delete removes the row and both files.
    let (status, _, _) = call(
        &ctx,
        Method::DELETE,
        &format!("/v1/library/tracks/{}", track.id),
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = call(
        &ctx,
        Method::GET,
        &audio_path,
        Some(&desktop.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let dir = ctx.state.config().library_dir.join(&account_id);
    assert!(!dir.join(format!("{}.wav", track.id)).exists());
    assert!(!dir.join(format!("{}.frames", track.id)).exists());
}

// ---------------------------------------------------------------------------
// WebSocket helpers
// ---------------------------------------------------------------------------

type WsClient =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn connect_ws(addr: SocketAddr, token: &str) -> WsClient {
    let mut request = format!("ws://{addr}/v1/ws").into_client_request().unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let (ws, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    ws
}

async fn send_client(ws: &mut WsClient, message: &ClientMessage) {
    let text = serde_json::to_string(message).unwrap();
    ws.send(WsMessage::Text(text.into())).await.unwrap();
}

async fn recv_until<F>(ws: &mut WsClient, label: &str, mut matches: F) -> ServerMessage
where
    F: FnMut(&ServerMessage) -> bool,
{
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let message = tokio::time::timeout(remaining, ws.next())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for {label}"))
            .unwrap_or_else(|| panic!("socket closed while waiting for {label}"))
            .unwrap_or_else(|err| panic!("socket error while waiting for {label}: {err}"));
        if let WsMessage::Text(text) = message {
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            if matches(&parsed) {
                return parsed;
            }
        }
    }
}

async fn drain_hello_sync(ws: &mut WsClient) -> (u64, bool, Option<String>) {
    recv_until(ws, "hello", |m| matches!(m, ServerMessage::Hello { .. })).await;
    match recv_until(ws, "sync_state", |m| matches!(m, ServerMessage::SyncState { .. })).await {
        ServerMessage::SyncState {
            playback_revision,
            sync_enabled,
            playback_device_id,
            ..
        } => (playback_revision, sync_enabled, playback_device_id),
        _ => unreachable!(),
    }
}

async fn ping_and_collect(
    ws: &mut WsClient,
    nonce: u64,
    label: &str,
) -> Vec<ServerMessage> {
    send_client(ws, &ClientMessage::Ping { nonce }).await;
    let mut seen = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let message = tokio::time::timeout(remaining, ws.next())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for pong ({label})"))
            .unwrap_or_else(|| panic!("socket closed ({label})"))
            .unwrap_or_else(|err| panic!("socket error ({label}): {err}"));
        if let WsMessage::Text(text) = message {
            let parsed: ServerMessage = serde_json::from_str(text.as_str()).unwrap();
            if matches!(parsed, ServerMessage::Pong { nonce: value } if value == nonce) {
                return seen;
            }
            seen.push(parsed);
        }
    }
}

fn sample_snapshot() -> PlaybackSnapshot {
    PlaybackSnapshot {
        owner_device_id: String::new(),
        owner_device_name: String::new(),
        source: harmonia_protocol::PlaybackSource::Soloist,
        status: PlaybackStatus::Playing,
        track: None,
        context: None,
        position: Default::default(),
        volume: Some(60),
        shuffle: false,
        repeat: Default::default(),
        queue: Default::default(),
        updated_at: 0,
        revision: 0,
    }
}

#[tokio::test]
async fn sync_mode_and_playback_device_gate_shared_playback() {
    let ctx = setup().await;
    let account_id = create_account(&ctx).await;
    let desktop = create_device(&ctx, &account_id, "Studio PC", Platform::Windows).await;
    let phone = create_device(&ctx, &account_id, "iPhone", Platform::Ios).await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = ctx.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut ws_desktop = connect_ws(addr, &desktop.access_token).await;
    let (_, enabled, device) = drain_hello_sync(&mut ws_desktop).await;
    assert!(enabled);
    assert!(device.is_none());
    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    let (_, enabled, device) = drain_hello_sync(&mut ws_phone).await;
    assert!(enabled);
    assert!(device.is_none());
    // desktop learns that the phone came online
    recv_until(&mut ws_desktop, "device_online", |m| {
        matches!(m, ServerMessage::DeviceOnline { .. })
    })
    .await;

    // Choose the PC as playback device.
    let (status, _, body) = call(
        &ctx,
        Method::PUT,
        "/v1/sync/device",
        Some(&phone.access_token),
        Some("application/json"),
        &[],
        serde_json::to_vec(&json!({ "device_id": desktop.device.id })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let settings: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings["sync_enabled"], true);
    assert_eq!(settings["playback_device_id"], desktop.device.id.as_str());
    for (ws, who) in [(&mut ws_desktop, "desktop"), (&mut ws_phone, "phone")] {
        match recv_until(ws, "sync_state after device", |m| {
            matches!(m, ServerMessage::SyncState { .. })
        })
        .await
        {
            ServerMessage::SyncState {
                sync_enabled,
                playback_device_id,
                ..
            } => {
                assert!(sync_enabled, "{who}");
                assert_eq!(playback_device_id.as_deref(), Some(desktop.device.id.as_str()), "{who}");
            }
            _ => unreachable!(),
        }
    }

    // Unknown device is rejected.
    let (status, _, _) = call(
        &ctx,
        Method::PUT,
        "/v1/sync/device",
        Some(&phone.access_token),
        Some("application/json"),
        &[],
        serde_json::to_vec(&json!({ "device_id": "no-such-device" })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Chosen desktop publishes playback; phone receives the snapshot.
    send_client(
        &mut ws_desktop,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    match recv_until(&mut ws_phone, "playback_snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await
    {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.owner_device_id, desktop.device.id);
            assert_eq!(snapshot.status, PlaybackStatus::Playing);
        }
        _ => unreachable!(),
    }

    // Phone is not the chosen device, so its playback_state is ignored.
    send_client(
        &mut ws_phone,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    let seen = ping_and_collect(&mut ws_desktop, 9001, "desktop after phone publish").await;
    assert!(
        !seen.iter().any(|m| matches!(m, ServerMessage::PlaybackSnapshot { .. })),
        "non-chosen phone must not publish shared playback: {seen:?}"
    );

    // Remote commands still route to the chosen device.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-play".into(),
            command: PlayerCommand::Pause,
        },
    )
    .await;
    match recv_until(&mut ws_desktop, "forwarded command", |m| {
        matches!(m, ServerMessage::PlaybackCommand { .. })
    })
    .await
    {
        ServerMessage::PlaybackCommand { command_id, command, .. } => {
            assert_eq!(command_id, "cmd-play");
            assert_eq!(command, PlayerCommand::Pause);
        }
        _ => unreachable!(),
    }
    send_client(
        &mut ws_desktop,
        &ClientMessage::CommandResult {
            command_id: "cmd-play".into(),
            ok: true,
            error: None,
        },
    )
    .await;
    recv_until(&mut ws_phone, "command_ack", |m| {
        matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-play")
    })
    .await;

    // Turn sync off: both devices learn the new mode.
    let (status, _, body) = call(
        &ctx,
        Method::PUT,
        "/v1/sync/mode",
        Some(&desktop.access_token),
        Some("application/json"),
        &[],
        serde_json::to_vec(&json!({ "enabled": false })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let settings: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(settings["sync_enabled"], false);
    for (ws, who) in [(&mut ws_desktop, "desktop"), (&mut ws_phone, "phone")] {
        match recv_until(ws, "sync_state disabled", |m| {
            matches!(m, ServerMessage::SyncState { .. })
        })
        .await
        {
            ServerMessage::SyncState { sync_enabled, .. } => assert!(!sync_enabled, "{who}"),
            _ => unreachable!(),
        }
    }

    // Unsynced: remote commands are refused and playback state stays local.
    send_client(
        &mut ws_phone,
        &ClientMessage::RemoteCommand {
            target_device_id: None,
            command_id: "cmd-unsynced".into(),
            command: PlayerCommand::Pause,
        },
    )
    .await;
    match recv_until(&mut ws_phone, "sync disabled ack", |m| {
        matches!(m, ServerMessage::CommandAck { command_id, .. } if command_id == "cmd-unsynced")
    })
    .await
    {
        ServerMessage::CommandAck { ok, error, .. } => {
            assert!(!ok);
            assert_eq!(error.as_deref(), Some("sync_disabled"));
        }
        _ => unreachable!(),
    }
    send_client(
        &mut ws_desktop,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    let seen = ping_and_collect(&mut ws_phone, 9002, "phone after unsynced publish").await;
    assert!(
        !seen.iter().any(|m| matches!(m, ServerMessage::PlaybackSnapshot { .. })),
        "unsynced playback must not be shared: {seen:?}"
    );

    // Live visualiser relay is off while unsynced.
    send_client(
        &mut ws_phone,
        &ClientMessage::VisualizerWatch { active: true },
    )
    .await;
    match recv_until(&mut ws_phone, "watch inactive while unsynced", |m| {
        matches!(m, ServerMessage::VisualizerWatchState { .. })
    })
    .await
    {
        ServerMessage::VisualizerWatchState { active } => assert!(!active),
        _ => unreachable!(),
    }
    let frame = VisualizerFrame {
        bands: vec![0.2; VISUALIZER_BAND_COUNT],
        waveform: vec![0.0; VISUALIZER_WAVE_COUNT],
        rms: 0.2,
        peak: 0.4,
        energy: 0.3,
        beat: false,
        sample_rate: 48_000,
    };
    send_client(&mut ws_desktop, &ClientMessage::VisualizerFrame { frame }).await;
    let seen = ping_and_collect(&mut ws_phone, 9003, "phone after unsynced frame").await;
    assert!(
        !seen.iter().any(|m| matches!(m, ServerMessage::VisualizerFrame { .. })),
        "no live frames while unsynced: {seen:?}"
    );

    // Sync back on and choose the phone: the desktop snapshot is cleared and
    // the phone becomes the one device allowed to publish.
    let (status, _, _) = call(
        &ctx,
        Method::PUT,
        "/v1/sync/mode",
        Some(&desktop.access_token),
        Some("application/json"),
        &[],
        serde_json::to_vec(&json!({ "enabled": true })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for (ws, _) in [(&mut ws_desktop, "desktop"), (&mut ws_phone, "phone")] {
        recv_until(ws, "sync_state enabled", |m| {
            matches!(m, ServerMessage::SyncState { .. })
        })
        .await;
    }
    let (status, _, _) = call(
        &ctx,
        Method::PUT,
        "/v1/sync/device",
        Some(&desktop.access_token),
        Some("application/json"),
        &[],
        serde_json::to_vec(&json!({ "device_id": phone.device.id })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Device switch publishes an idle shared snapshot and a sync_state.
    let mut saw_idle = false;
    let mut saw_sync = false;
    while !(saw_idle && saw_sync) {
        match recv_until(&mut ws_phone, "device change", |m| {
            matches!(
                m,
                ServerMessage::PlaybackSnapshot { .. } | ServerMessage::SyncState { .. }
            )
        })
        .await
        {
            ServerMessage::PlaybackSnapshot { snapshot } => {
                assert_eq!(snapshot.status, PlaybackStatus::Idle);
                assert!(snapshot.track.is_none());
                saw_idle = true;
            }
            ServerMessage::SyncState {
                playback_device_id, ..
            } => {
                assert_eq!(playback_device_id.as_deref(), Some(phone.device.id.as_str()));
                saw_sync = true;
            }
            _ => unreachable!(),
        }
    }
    // Drain desktop's copies too so later reads start clean.
    let mut desktop_sync = false;
    while !desktop_sync {
        match recv_until(&mut ws_desktop, "desktop device change", |m| {
            matches!(
                m,
                ServerMessage::PlaybackSnapshot { .. } | ServerMessage::SyncState { .. }
            )
        })
        .await
        {
            ServerMessage::SyncState { playback_device_id, .. } => {
                assert_eq!(playback_device_id.as_deref(), Some(phone.device.id.as_str()));
                desktop_sync = true;
            }
            _ => {}
        }
    }

    // Desktop (no longer chosen) is ignored; phone is accepted.
    send_client(
        &mut ws_desktop,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    let seen = ping_and_collect(&mut ws_phone, 9004, "phone after old owner publish").await;
    assert!(!seen.iter().any(|m| matches!(m, ServerMessage::PlaybackSnapshot { .. })));

    send_client(
        &mut ws_phone,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    match recv_until(&mut ws_desktop, "phone snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await
    {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.owner_device_id, phone.device.id);
            assert_eq!(snapshot.owner_device_name, "iPhone");
        }
        _ => unreachable!(),
    }

    let _ = ws_desktop.close(None).await;
    let _ = ws_phone.close(None).await;
    server.abort();
}

#[tokio::test]
async fn revoking_chosen_idle_device_clears_choice_and_stale_snapshot() {
    let ctx = setup().await;
    let account_id = create_account(&ctx).await;
    let desktop = create_device(&ctx, &account_id, "Studio PC", Platform::Windows).await;
    let phone = create_device(&ctx, &account_id, "iPhone", Platform::Ios).await;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_router = ctx.router.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            server_router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });

    let mut ws_desktop = connect_ws(addr, &desktop.access_token).await;
    drain_hello_sync(&mut ws_desktop).await;
    let mut ws_phone = connect_ws(addr, &phone.access_token).await;
    drain_hello_sync(&mut ws_phone).await;
    recv_until(&mut ws_desktop, "device_online", |m| {
        matches!(m, ServerMessage::DeviceOnline { .. })
    })
    .await;

    // Pick the phone while nothing is playing.
    let (status, _, body) = call(
        &ctx,
        Method::PUT,
        "/v1/sync/device",
        Some(&desktop.access_token),
        Some("application/json"),
        &[],
        serde_json::to_vec(&json!({ "device_id": phone.device.id })).unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    for (ws, who) in [(&mut ws_desktop, "desktop"), (&mut ws_phone, "phone")] {
        match recv_until(ws, "sync_state chosen phone", |m| {
            matches!(m, ServerMessage::SyncState { .. })
        })
        .await
        {
            ServerMessage::SyncState {
                playback_device_id, ..
            } => {
                assert_eq!(
                    playback_device_id.as_deref(),
                    Some(phone.device.id.as_str()),
                    "{who}"
                );
            }
            _ => unreachable!(),
        }
    }

    // Phone publishes an idle snapshot, so the stored session names it as owner.
    let mut idle = sample_snapshot();
    idle.status = PlaybackStatus::Idle;
    idle.track = None;
    send_client(
        &mut ws_phone,
        &ClientMessage::PlaybackState { snapshot: idle },
    )
    .await;
    match recv_until(&mut ws_desktop, "phone idle snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await
    {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.owner_device_id, phone.device.id);
            assert_eq!(snapshot.status, PlaybackStatus::Idle);
            assert_eq!(snapshot.revision, 1);
        }
        _ => unreachable!(),
    }

    // Phone signs out while chosen and idle: the stale session and choice clear.
    let (status, _, body) = call(
        &ctx,
        Method::POST,
        "/v1/logout",
        Some(&phone.access_token),
        None,
        &[],
        Vec::new(),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "{}",
        String::from_utf8_lossy(&body)
    );
    match recv_until(&mut ws_desktop, "cleared idle snapshot", |m| {
        matches!(m, ServerMessage::PlaybackSnapshot { .. })
    })
    .await
    {
        ServerMessage::PlaybackSnapshot { snapshot } => {
            assert_eq!(snapshot.status, PlaybackStatus::Idle);
            assert!(snapshot.track.is_none());
            assert!(snapshot.owner_device_id.is_empty());
            assert_eq!(snapshot.revision, 2);
        }
        _ => unreachable!(),
    }
    match recv_until(&mut ws_desktop, "sync_state after chosen device left", |m| {
        matches!(m, ServerMessage::SyncState { .. })
    })
    .await
    {
        ServerMessage::SyncState {
            sync_enabled,
            playback_device_id,
            playback,
            ..
        } => {
            assert!(sync_enabled);
            assert!(playback_device_id.is_none());
            assert!(playback.map(|s| s.track.is_none()).unwrap_or(true));
        }
        _ => unreachable!(),
    }

    // The remaining PC can publish again and is adopted as the chosen device.
    send_client(
        &mut ws_desktop,
        &ClientMessage::PlaybackState {
            snapshot: sample_snapshot(),
        },
    )
    .await;
    let tablet = create_device(&ctx, &account_id, "iPad", Platform::Ios).await;
    let mut ws_tablet = connect_ws(addr, &tablet.access_token).await;
    let (revision, enabled, chosen) = drain_hello_sync(&mut ws_tablet).await;
    assert!(enabled);
    assert_eq!(revision, 3);
    assert_eq!(chosen.as_deref(), Some(desktop.device.id.as_str()));

    let _ = ws_desktop.close(None).await;
    let _ = ws_tablet.close(None).await;
    server.abort();
}
