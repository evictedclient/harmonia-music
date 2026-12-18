//! Windows System Media Transport Controls (SMTC) integration.
//!
//! Publishes the synced now-playing snapshot to Windows so the media overlay,
//! hardware media keys and apps that read media sessions can detect and control
//! Harmonia playback. The track cover is published as the session thumbnail so
//! other apps that read media sessions show the artwork instead of a placeholder
//! note icon. Button presses are routed back to the local Soloist or to the
//! remote playback owner.

#[cfg(target_os = "windows")]
mod platform {
    use harmonia_protocol::{PlaybackSnapshot, PlaybackStatus, PlayerCommand};
    use std::ffi::c_void;
    use std::sync::mpsc::{self, Sender};
    use std::sync::OnceLock;
    use tauri::{AppHandle, Manager};
    use windows::core::{factory, HSTRING};
    use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Storage::Streams::RandomAccessStreamReference;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;

    enum Update {
        Snapshot(Option<PlaybackSnapshot>),
    }

    static TX: OnceLock<Sender<Update>> = OnceLock::new();

    pub fn init(app: AppHandle, hwnd: isize) {
        if TX.get().is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel::<Update>();
        if TX.set(tx).is_err() {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("harmonia-smtc".into())
            .spawn(move || {
                if let Err(err) = run(app, hwnd, rx) {
                    tracing::debug!(error = %err, "Windows media session is unavailable");
                }
            });
        if let Err(err) = spawned {
            tracing::debug!(error = %err, "could not start Windows media session thread");
        }
    }

    pub fn update(snapshot: Option<&PlaybackSnapshot>) {
        if let Some(tx) = TX.get() {
            let _ = tx.send(Update::Snapshot(snapshot.cloned()));
        }
    }

    pub fn clear() {
        update(None);
    }

    fn tick_ms(ms: u64) -> TimeSpan {
        TimeSpan {
            Duration: (ms.min(i64::MAX as u64) as i64).saturating_mul(10_000),
        }
    }

    /// Return a validated HTTPS cover URL. Windows only loads thumbnails from
    /// http, https, ms-appx and ms-appdata URIs; Harmonia covers must be HTTPS.
    fn cover_uri(cover_url: Option<&str>) -> Option<String> {
        let raw = cover_url?.trim();
        if raw.is_empty() || raw.len() > 2048 {
            return None;
        }
        let parsed = url::Url::parse(raw).ok()?;
        if parsed.scheme() != "https" || parsed.host_str().is_none() {
            return None;
        }
        Some(parsed.to_string())
    }

    /// Pick the first usable cover URL: the track cover, then the album cover.
    fn resolve_cover(track_cover: Option<&str>, album_cover: Option<&str>) -> Option<String> {
        cover_uri(track_cover).or_else(|| cover_uri(album_cover))
    }

    /// Build the SMTC thumbnail reference from a validated HTTPS cover URL.
    /// Windows fetches the image when a media-session reader opens the stream.
    fn cover_thumbnail(cover_url: &str) -> Option<RandomAccessStreamReference> {
        let uri = Uri::CreateUri(&HSTRING::from(cover_url)).ok()?;
        RandomAccessStreamReference::CreateFromUri(&uri).ok()
    }

    fn display_key(
        uri: &str,
        title: &str,
        artist: &str,
        album: &str,
        cover_url: Option<&str>,
    ) -> String {
        format!(
            "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
            uri,
            title,
            artist,
            album,
            cover_url.unwrap_or("")
        )
    }

    fn run(app: AppHandle, hwnd: isize, rx: mpsc::Receiver<Update>) -> windows::core::Result<()> {
        // SAFETY: initializes COM for this dedicated thread; failure when COM
        // is already initialized is harmless.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let interop: ISystemMediaTransportControlsInterop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as *mut c_void)) }?;

        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(false)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        controls.SetIsFastForwardEnabled(false)?;
        controls.SetIsRewindEnabled(false)?;

        let button_app = app.clone();
        controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(move |_, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let button = args.Button()?;
            let action = match button {
                SystemMediaTransportControlsButton::Play => Some("play"),
                SystemMediaTransportControlsButton::Pause => Some("pause"),
                SystemMediaTransportControlsButton::Stop => Some("pause"),
                SystemMediaTransportControlsButton::Next => Some("next"),
                SystemMediaTransportControlsButton::Previous => Some("previous"),
                _ => None,
            };
            if let Some(action) = action {
                let app = button_app.clone();
                tauri::async_runtime::spawn(async move {
                    dispatch_action(app, action, None).await;
                });
            }
            Ok(())
        }))?;

        let seek_app = app.clone();
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            PlaybackPositionChangeRequestedEventArgs,
        >::new(move |_, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let ticks = args.RequestedPlaybackPosition()?.Duration.max(0);
            let seek_ms = (ticks / 10_000).max(0) as u64;
            let app = seek_app.clone();
            tauri::async_runtime::spawn(async move {
                dispatch_action(app, "seek", Some(seek_ms)).await;
            });
            Ok(())
        }))?;

        let updater = controls.DisplayUpdater()?;
        let mut showing_track: Option<String> = None;
        let mut last_status: Option<i32> = None;

        while let Ok(Update::Snapshot(snapshot)) = rx.recv() {
            let active = snapshot
                .as_ref()
                .filter(|snap| snap.track.is_some() && snap.status != PlaybackStatus::Idle);
            let Some(snapshot) = active else {
                showing_track = None;
                last_status = None;
                let _ = controls.SetPlaybackStatus(MediaPlaybackStatus::Stopped);
                let _ = updater.ClearAll();
                let _ = updater.Update();
                let _ = controls.SetIsEnabled(false);
                continue;
            };
            let Some(track) = snapshot.track.as_ref() else {
                continue;
            };
            let artist = track.artist_line();
            let album = track.album.name.clone();
            let cover_url =
                resolve_cover(track.cover_url.as_deref(), track.album.cover_url.as_deref());
            let key = display_key(
                &track.uri,
                &track.title,
                &artist,
                &album,
                cover_url.as_deref(),
            );
            if showing_track.as_deref() != Some(key.as_str()) {
                let _ = controls.SetIsEnabled(true);
                let _ = updater.ClearAll();
                let _ = updater.SetType(MediaPlaybackType::Music);
                let _ = updater.SetAppMediaId(&HSTRING::from("app.harmonia.desktop"));
                if let Ok(music) = updater.MusicProperties() {
                    let _ = music.SetTitle(&HSTRING::from(track.title.clone()));
                    let _ = music.SetArtist(&HSTRING::from(artist));
                    let _ = music.SetAlbumTitle(&HSTRING::from(album));
                }
                if let Some(cover_url) = cover_url.as_deref() {
                    match cover_thumbnail(cover_url) {
                        Some(thumbnail) => {
                            if let Err(err) = updater.SetThumbnail(&thumbnail) {
                                tracing::debug!(error = %err, "could not set Windows media thumbnail");
                            }
                        }
                        None => {
                            tracing::debug!("could not create Windows media thumbnail reference");
                        }
                    }
                }
                let _ = updater.Update();
                showing_track = Some(key);
            }

            let status = match snapshot.status {
                PlaybackStatus::Playing => MediaPlaybackStatus::Playing,
                PlaybackStatus::Paused | PlaybackStatus::Idle => MediaPlaybackStatus::Paused,
                PlaybackStatus::Buffering => MediaPlaybackStatus::Changing,
            };
            if last_status != Some(status.0) {
                let _ = controls.SetPlaybackStatus(status);
                last_status = Some(status.0);
            }

            let now = crate::state::now_ms();
            let elapsed = ((now - snapshot.position.timestamp_ms).max(0) as f64
                * snapshot.position.speed.max(0.0))
            .round() as u64;
            let duration = track.duration_ms;
            let mut position = snapshot.position.position_ms.saturating_add(elapsed);
            if duration > 0 {
                position = position.min(duration);
            }
            if let Ok(timeline) = SystemMediaTransportControlsTimelineProperties::new() {
                let _ = timeline.SetStartTime(TimeSpan { Duration: 0 });
                let _ = timeline.SetMinSeekTime(TimeSpan { Duration: 0 });
                let _ = timeline.SetEndTime(tick_ms(duration));
                let _ = timeline.SetMaxSeekTime(tick_ms(duration));
                let _ = timeline.SetPosition(tick_ms(position));
                let _ = controls.UpdateTimelineProperties(&timeline);
            }
        }
        Ok(())
    }

    async fn dispatch_action(app: AppHandle, action: &'static str, seek_ms: Option<u64>) {
        let Some(state) = app.try_state::<std::sync::Arc<crate::state::HostState>>() else {
            return;
        };
        let state = state.inner().clone();
        let command = match action {
            "play" => PlayerCommand::Play { uri: None },
            "pause" => PlayerCommand::Pause,
            "next" => PlayerCommand::Next,
            "previous" => PlayerCommand::Previous,
            "seek" => match seek_ms {
                Some(position_ms) => PlayerCommand::Seek { position_ms },
                None => return,
            },
            _ => return,
        };
        let local_id = state.local_device_id();
        let owner = state
            .playback
            .lock()
            .expect("playback lock poisoned")
            .as_ref()
            .map(|snapshot| snapshot.owner_device_id.clone())
            .unwrap_or_default();
        if owner.is_empty() || local_id.as_deref() == Some(owner.as_str()) {
            let _ = state.execute_local_command(&command).await;
        } else {
            let command_id = uuid::Uuid::new_v4().to_string();
            let _ = state.send_ws(harmonia_protocol::ClientMessage::RemoteCommand {
                target_device_id: Some(owner),
                command_id,
                command,
            });
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn cover_uri_accepts_only_https_urls() {
            assert_eq!(
                cover_uri(Some(" https://i.scdn.co/image/abc ")),
                Some("https://i.scdn.co/image/abc".into())
            );
            assert_eq!(cover_uri(Some("http://i.scdn.co/image/abc")), None);
            assert_eq!(cover_uri(Some("file:///C:/cover.png")), None);
            assert_eq!(cover_uri(Some("data:image/png;base64,AAAA")), None);
            assert_eq!(cover_uri(Some("   ")), None);
            assert_eq!(cover_uri(None), None);
            let too_long = format!("https://i.scdn.co/{}", "a".repeat(2048));
            assert_eq!(cover_uri(Some(&too_long)), None);
            assert_eq!(
                resolve_cover(
                    Some("http://i.scdn.co/bad"),
                    Some("https://i.scdn.co/album")
                ),
                Some("https://i.scdn.co/album".into())
            );
            assert_eq!(
                resolve_cover(
                    Some("https://i.scdn.co/track"),
                    Some("https://i.scdn.co/album")
                ),
                Some("https://i.scdn.co/track".into())
            );
            assert_eq!(resolve_cover(Some("file:///x"), Some("not a url")), None);
            assert_eq!(resolve_cover(None, None), None);
            assert_eq!(
                display_key(
                    "spotify:track:1",
                    "Song",
                    "Artist",
                    "Album",
                    Some("https://a/1")
                ),
                "spotify:track:1\u{1f}Song\u{1f}Artist\u{1f}Album\u{1f}https://a/1"
            );
            assert_ne!(
                display_key(
                    "spotify:track:1",
                    "Song",
                    "Artist",
                    "Album",
                    Some("https://a/1")
                ),
                display_key(
                    "spotify:track:1",
                    "Song",
                    "Artist",
                    "Album",
                    Some("https://a/2")
                )
            );
        }

        #[test]
        fn builds_thumbnail_reference_for_https_cover() {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            assert!(cover_thumbnail(
                "https://i.scdn.co/image/ab67616d0000b273000000000000000000000000"
            )
            .is_some());
            assert!(cover_thumbnail("").is_none());
            assert!(cover_thumbnail("not a uri").is_none());
        }
    }
}

#[cfg(target_os = "windows")]
pub use platform::{clear, init, update};

#[cfg(not(target_os = "windows"))]
mod stub {
    use harmonia_protocol::PlaybackSnapshot;
    use tauri::AppHandle;

    pub fn init(_app: AppHandle, _hwnd: isize) {}
    pub fn update(_snapshot: Option<&PlaybackSnapshot>) {}
    pub fn clear() {}
}

#[cfg(not(target_os = "windows"))]
pub use stub::{clear, init, update};
