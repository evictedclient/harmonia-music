//! Windows System Media Transport Controls (SMTC) integration.
//!
//! Publishes the synced now-playing snapshot to Windows so the media overlay,
//! hardware media keys and apps that read media sessions can detect and control
//! Harmonia playback. Button presses are routed back to the local Soloist or to
//! the remote playback owner.

#[cfg(target_os = "windows")]
mod platform {
    use harmonia_protocol::{PlaybackSnapshot, PlaybackStatus, PlayerCommand};
    use std::ffi::c_void;
    use std::sync::mpsc::{self, Sender};
    use std::sync::OnceLock;
    use tauri::{AppHandle, Manager};
    use windows::core::{factory, HSTRING};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
        SystemMediaTransportControls, SystemMediaTransportControlsButton,
        SystemMediaTransportControlsButtonPressedEventArgs,
        SystemMediaTransportControlsTimelineProperties,
    };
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

    fn run(
        app: AppHandle,
        hwnd: isize,
        rx: mpsc::Receiver<Update>,
    ) -> windows::core::Result<()> {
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
            let key = format!("{}\u{1f}{}\u{1f}{}\u{1f}{}", track.uri, track.title, artist, album);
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
