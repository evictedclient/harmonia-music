# Harmonia — using the app

## The desktop window

Harmonia draws its own title bar at the top of the window: brand mark and
name on the left, minimise, maximise/restore and close on the right. Drag the
bar to move the window. The whole window is rounded and uses the same marine
background. Closing with **X** hides Harmonia to the tray (see below).

Harmonia has four moving parts on screen:

- **Left rail** — Home, Search, Library, Liked songs and Devices, followed by
  your playlists. Collapse it with the chevron next to the wordmark.
- **Content** — whichever page you opened. Back/forward buttons and the
  search field live in the top bar.
- **Resonance stage** — the Now Playing panel on the right. It holds the
  album sleeve, live visualiser, track identity, mode/palette controls,
  lyrics card and the next few queue entries. Use the expand button for the
  full-window Stage, or hide/show the panel with the **Stage** button in the
  top bar.
- **Transport dock** — always at the bottom: cover, title and artist, like
  button, shuffle, previous, play/pause, next, repeat, seek bar with local
  time interpolation, visualiser toggle, lyrics, queue, volume and the device
  chip.

Closing the window with **X** hides Harmonia to the system tray instead of
quitting. Music keeps playing, the sync connection stays up, and your iPhone
can still control playback and mirror the visualiser. Left-click the tray
icon or choose **Open Harmonia** to bring the window back; the tray menu also
has **Play / Pause** and **Quit Harmonia**. Quit stops Soloist and exits
Harmonia. Launching Harmonia again while it is hidden brings the existing
window back instead of starting a second copy.

### Sync, playback device and server songs

- **Sync / Unsync**: the top bar has a **Synced / Unsynced** button (also in
  the rail footer and the Devices modal). Click it to switch between one
  shared playback session and independent playback. The same button is in
  the iPhone Now Playing screen and on the iPhone Devices tab. Both devices
  show the same mode.
- **Choose the playback device**: while synced, a device picker in the top
  bar and a **Sync** section in the Devices modal list your signed-in devices
  (this PC and your iPhone). Pick **Play from here** on the device that should
  play. When this PC is chosen, the iPhone shows the shared track and its
  controls send commands to it. Switching to the iPhone (from the PC or with
  **Play from → This iPhone** on the phone) pauses and stops Soloist on the
  PC, so the computer disappears from Spotify's device list and mobile
  Spotify plays on the phone. If Soloist was playing or paused on a Spotify
  song, Harmonia sends its track URI to the iPhone over its own WebSocket
  (not Spotify Connect) and the Harmonia app opens it in the official
  Spotify app when the app is active; if the app is in the background, open
  Spotify on the phone and tap the song. Switching back to this PC restarts
  Soloist and returns to local playback.
- **Unsynced**: when you click **Unsync**, each device plays its own music.
  This PC keeps playing through Soloist while the iPhone can play its own
  local files or server songs at the same time. When you start Spotify on
  the iPhone while unsynced, the iPhone asks the PC to stop Soloist so mobile
  Spotify does not connect back to the desktop; pressing Play on the PC
  restarts Soloist and takes playback back. Spotify allows only one active
  stream per account. Remote commands and the live visualiser relay are off
  while unsynced.
- **Spotify songs on the iPhone**: tap any Spotify song, album, playlist or
  artist on the iPhone. Harmonia selects **This iPhone** as the playback
  device, stops Soloist on the PC, and opens the item in the official Spotify
  app on the iPhone with a `spotify:` link. This uses no Spotify Connect and
  no upload. Spotify Premium is needed. While synced with the PC as the
  chosen playback device, tapping a Spotify song on the iPhone sends it to
  the PC over the Harmonia WebSocket (the PC plays it in Soloist); choose
  **Play from → This iPhone** (or unsync) to play on the phone. For Spotify
  on the iPhone, controls such as pause, seek and queue are in the Spotify
  app or on the Lock Screen; Harmonia cannot see or control the other app's
  playback. Tapping a local file or a Harmonia library song switches
  playback to the iPhone first.
- **Harmonia library (server songs)**: on the iPhone open **Library →
  Harmonia library** (or **Devices → Harmonia library**). Tap **Upload songs**
  and pick MP3, M4A, WAV or FLAC files from Files. Each upload is saved on your
  Harmonia server (up to 40 MiB and 60 minutes per song); the server computes
  visualiser frames when the upload finishes. Tap a song to play it on the
  iPhone; it downloads once and plays without the PC, Spotify or a synced
  session. Lock-screen controls work. The trash button asks for
  confirmation, then deletes the song, its audio and its baked visuals from
  the server.
- **Baked visuals**: server songs show **Baked visuals · Harmonia library**
  in Now Playing. The iPhone fetches the saved frames from the server and
  plays them in step with the song, so visuals work even when the PC is off
  or unsynced. Local files still use live on-device FFT visuals; when the PC
  plays the shared session, its live visuals still mirror to the iPhone.
- On the iPhone, if the PC is currently the chosen playback device, tapping
  a Spotify song sends it to the PC. Tapping a local file or a server song
  switches the playback device to this iPhone first. If you are unsynced,
  tapping a song plays it on this iPhone.

### Finding music

- **Search**: type in the top bar and press Enter, or use `/` or `Ctrl+K`.
  Search supports Songs, Albums, Artists and Playlists. Spotify Development
  Mode returns at most 10 items per type per request; use **Load more** to
  page.
- **Home**: greeting, recently played tracks, your playlists, saved albums
  and top tracks/artists. Sections Spotify withholds for your app are omitted
  rather than shown as errors.
- **Library**: Playlists, Liked songs, Albums and Artists. You can create a
  playlist, add or remove tracks, reorder tracks on playlists you own, and
  save/unsave items.
- **Playlists you do not own** show a clear note when Spotify does not
  disclose their items. You can still press Play or Shuffle; the URI is sent
  to your player.

### Playing music

- Press Play on a track, album, playlist or artist. Harmonia sends the
  matching Spotify URI or track to the active player.
- Windows media controls — the media overlay, hardware media keys and apps
  that read Windows media sessions — show the current title, artist, album
  and cover art. Their play, pause, previous, next and seek controls act on
  Harmonia (or on the chosen playback device while synced).
- On iPhone, the Lock Screen, Control Center, Dynamic Island and other apps
  that read iOS Now Playing show the current title, artist, album and cover
  art for local files, Harmonia library songs and PC-owned playback. Their
  play, pause, previous, next and seek controls act on Harmonia's current
  playback target. When Spotify plays in its own app on the iPhone, the
  Spotify app owns the Lock Screen controls.
- If your PC's Soloist is not set up, the app tells you and points to
  Settings → Soloist. It does not fake playback. With Soloist stopped, you
  can still play Spotify in the official app on this iPhone, or use
  **Devices → Spotify Connect** on the desktop to move playback to another
  Connect device.
- The device chip in the dock names the current playback owner. If another
  device (for example your iPhone) owns playback, controls are sent to it
  over the sync WebSocket and the dock updates when the new state arrives.
- **Queue** opens a drawer with what is playing, what is next and what
  played before. "Add to queue" inserts a track as the next item (Soloist's
  `add_to_queue`). Removing or jumping to an arbitrary queue entry is not
  supported by Soloist.
- **Device picker / Devices (desktop)** lists Spotify Connect devices (your
  Soloist device, a phone running the official Spotify app, speakers).
  **Move playback here** asks Spotify to transfer the session; the position
  is kept by Spotify Connect. The iPhone app does not use Spotify Connect.

### Keyboard shortcuts

| Key | Action |
| --- | --- |
| `Space` | Play / pause |
| `←` / `→` | Seek back / forward 5 seconds (`Shift` = 15 seconds) |
| `↑` / `↓` | Volume up / down |
| `M` | Mute toggle |
| `S` | Shuffle |
| `R` | Cycle repeat off → context → track |
| `F` | Like / unlike the current track |
| `Q` | Queue drawer |
| `V` | Toggle the Resonance stage |
| `L` | Show / hide lyrics for the current track |
| `/` or `Ctrl+K` | Focus search |
| `Esc` | Close overlays and dialogs, then lyrics when no overlay is open |

Shortcuts are ignored while you type in a field.

## The Resonance stage and visualiser

Harmonia analyses only the audio from Soloist's process tree (the process
Harmonia started and its children) using Windows process loopback (WASAPI)
and a 2048-point FFT in Rust. Other apps on the PC do not change the visuals.
This needs Windows 11 (build 20348 or newer). Frames arrive about 30 times a
second; the canvas interpolates to display refresh. Nothing is recorded.

Five modes:

- **Spectrum** — 64 logarithmic bands with peak caps and soft reflections.
- **Bloom** — radial petals that open with low-frequency energy.
- **Ribbon** — layered oscilloscope traces.
- **Drift** — particles lifted by energy and beat.
- **Horizon** — spectral ridges beneath a pulsing lantern disc.

Five palettes: Lantern (gold/coral), Tidal (mint/blue), Orchid
(violet/pink), Coral (coral/peach), Mono (shell/grey). You can tune
**Sensitivity** (0.5–2.0), **Smoothing** (0–0.95) and **Mirror**.
Sensitivity is boosted 3× in the desktop and iPhone renderers. Visuals follow
the song rather than Soloist's volume: the shared analyser normalises
loudness before drawing, so turning Soloist up or down keeps the bars moving
by the same amount. Settings are saved locally and synced to your other
signed-in devices.

The source badge reads **Live from the song** while audible Soloist audio has
arrived within the last 1.2 s, and returns to **Ambient** during silence. When
Soloist is not running or capture is unavailable, visuals pause
with a plain reason and playback continues normally. When nothing is playing,
a quiet ambient state runs; it is not presented as live data.

**iPhone mirrors the PC stage.** While the PC owns a playing track, open Now
Playing on the iPhone and the desktop sends the same 64-band/128-waveform
frames over the sync WebSocket; the iPhone runs the same renderer, so mode,
palette, smoothing, mirror and motion match the PC. Only compact spectrum
numbers travel, never audio, and the backend relays them only to your signed-in
devices without storing them. The phone asks for frames only while Now Playing
is open, the app is active and the PC owns a playing track. The iPhone source
badge reads **Live from <PC name>**, or **Waiting for PC visuals** if frames
stop. Only the PC that owns playback captures and relays frames; another
signed-in PC does not send its own audio to the phone. When the iPhone itself plays Spotify in the official app, iOS forbids
capture, so that case stays ambient; local files use live on-device FFT.

To reduce CPU use, Harmonia stops capture when you disable the stage and no
remote watcher is active, and pauses drawing while the window is hidden.
Reduced Motion (`prefers-reduced-motion` or Settings → Appearance) calms the
motion.

## Lyrics

Press **L** or use the speech-bubble Lyrics button in the dock, Resonance stage
header or full Stage overlay to show lyrics for the current track. In the side
stage the lyrics card replaces the mode/palette controls and queue; in the
full Stage overlay it replaces the queue card. Close it with the card's X, the
same button, or the overlay's Lyrics button. **Esc** closes the lyrics card
when no overlay is open; in the full Stage overlay, Esc closes the overlay
first and the lyrics card stays open for the next time.

Lyrics come from LRCLIB (<https://lrclib.net>), a free public lyrics database.
The desktop host looks up the title, artist, album and duration; the request
carries no account, token or device data. When synced lyrics exist, the
current line is highlighted and follows playback, and clicking a line seeks to
it. Other tracks show plain text when available, an instrumental note, or a
not-found message; not-found and failed lookups both offer **Try again**.
Found lyrics stay in memory for the session, while a not-found result is
looked up again next time.

On iPhone, open lyrics with the speech-bubble button in the Now Playing top
bar. The lyrics card replaces the visualiser controls and Up next while open;
close it with the card's X or the same button. Synced lyrics highlight and
auto-scroll with playback, and tapping a line seeks to it. Plain text,
instrumental, not found (with **Try again**), loading and error states match
the desktop app. The iPhone app looks up lyrics directly on LRCLIB over HTTPS
with no account, token or device data.

## Soloist

- Soloist is your own executable from Spotify with your own API key. Enter
  both in Settings → Soloist. The API key goes to Windows Credential Manager
  and is never shown again.
- The first time, pick the Soloist device in the official Spotify app once to
  authorize its Connect session. After that it reconnects by itself. Harmonia
  shows a reminder if it is waiting for Spotify login.
- Harmonia runs Soloist with a loopback-only WebSocket on an OS-chosen port.
  The log is never written to disk by Harmonia; Soloist's own output is
  suppressed.
- A Soloist build is valid for 90 days. When it exits with code 10, Settings
  shows **Expired** and a toast tells you to download a newer build.
- Soloist supports lossless audio, crossfade, automix, Jam, Smart Shuffle and
  loudness normalisation when your Spotify account and build allow them.
  Configure those in the Spotify app/Soloist as usual; Harmonia mirrors the
  playback state it receives.

## Phones, pairing and remote control

- **Link your phone**: Devices → Link your phone shows a QR code and a
  countdown (2 minutes, single use). Scan it with Harmonia on iOS, or copy the
  link and paste it in the app. When claimed, the desktop shows "iPhone
  linked." and the device appears in the list.
- **On the phone**: scan the QR to log in and link in one step. The phone
  stores its own device tokens in the Keychain. You can also sign in with
  Spotify directly from the phone with the fallback flow.
- **Remote control**: when the desktop owns playback, the phone shows what is
  playing and next in the queue. Play/pause, next/previous, seek, volume,
  shuffle, repeat, add to queue and choosing a track send remote commands over
  the backend WebSocket. Commands are acknowledged or reported as failed; a
  failed command shows a toast.
- **Sign out** on a device from its own row in Devices ("Sign out this PC" on
the desktop, "Sign out" on the "This iPhone" row in the app) with a
confirmation dialog. Each device keeps its own sign-in: signing out on one
device never signs out the others, and devices cannot sign each other out.
Signing out pauses playback, revokes that device's tokens immediately, closes
its WebSocket, and makes it sign out. The device needs a new QR code to sign
in again.

## Spotify, local files and server songs on the phone

1. **Spotify on this iPhone.** Choose **This iPhone** under **Play from**,
   or just tap a Spotify song in Harmonia on the iPhone. Harmonia stops
   Soloist on the PC (if it is running) and opens the official Spotify app
   with `spotify:<type>:<id>`. Spotify plays full tracks on the iPhone itself;
   this needs Spotify Premium, works wherever the phone has internet, and
   needs no upload. Harmonia does not use Spotify Connect and cannot control
   the Spotify app's playback, queue or volume; use the Spotify app or the
   Lock Screen for those. Returning to Harmonia shows an empty state with
   **Open Spotify**. If the PC was playing or paused on a Spotify song when
   you switched, the PC sends its track URI to the iPhone over the Harmonia
   WebSocket and the app opens that song in Spotify.
2. **Harmonia library.** Server songs stream from your Harmonia server and
   play with visuals baked on upload; they work without the PC.
3. **Local files.** Import audio files you own (Files picker). Harmonia plays
   them with `AVAudioEngine`, supports queue, shuffle, repeat, seeking,
   background audio and lock-screen controls, and shows real FFT visuals
   computed by the shared Rust DSP. Local files work without the desktop and
   without Spotify.

iOS does not permit apps to capture the audio of another app. Visuals for
Spotify playback in the Spotify app are therefore not shown; when the PC owns
playback, the phone mirrors the PC's live visuals instead (see above). The
phone cannot stream full Spotify tracks inside Harmonia itself: Spotify has
no official third-party iOS streaming SDK (the old mobile SDK shut down in
2022, and the Web Playback SDK is a Connect device that needs Premium), and
unofficial clients are unreliable and against Spotify's terms. Harmonia uses
the official app without Spotify Connect instead of pretending otherwise.

### Choosing the phone vs the PC

- Spotify on the PC is played by Soloist, which appears as a Spotify Connect
  device. Mobile Spotify remembers the last active device, so when Soloist is
  running, pressing Play in the phone's Spotify app can control the PC
  instead of playing on the phone.
- To make the iPhone play Spotify: turn sync on and choose **This iPhone**
  under **Play from** (in Now Playing, Devices, or the Playback target
  sheet). Harmonia stops Soloist on the PC and removes it from Spotify's
  device list; mobile Spotify then plays on the phone. While synced with
  **This iPhone** chosen, Harmonia keeps Soloist stopped.
- Choosing the PC again, or starting playback on the PC while unsynced,
  restarts Soloist, so mobile Spotify can connect to the PC again.
- Harmonia only stops Soloist that it started itself. If you run Soloist
  separately, quit it on the PC when you want Spotify to play on the phone.
- Without sync, mobile Spotify can still pick the PC as its active device
  when Soloist is running; use sync with **This iPhone** chosen, or stop
  Soloist on the PC, when you want playback to stay on the phone.

## History and settings

- Every new track start while playing is appended to your account history.
  Open it from the account menu or Home; clear it from the history page.
  History syncs across devices through the backend.
- Settings are grouped into Playback, Visualiser, Appearance, Soloist and
  Account. They are saved locally immediately and synced to the account when
  online. If you change settings offline, those local edits are sent when the
  WebSocket reconnects.
- **Account** shows the backend, this device and linked count. Sign out
  revokes the session on the server and removes tokens from Credential
  Manager.

## Updates

- **Windows app:** Harmonia checks for updates shortly after start-up and
every six hours, then downloads, verifies the signature and installs a newer
release automatically, reopening the app. You can also use **Check for
updates** in Settings → Account; when an update is found, **Install and
restart** runs it immediately. Releases before v0.2.0 do not have the updater
built in, so a one-time manual install of v0.2.0 or later is needed.
- **iPhone app:** Settings → Updates shows the installed version and checks
GitHub for a newer release automatically after sign-in and on demand. iOS
cannot replace a sideloaded app by itself, so an available update shows its
release notes with **Open release page** and **Download IPA** buttons; install
the new IPA over the existing app with SideStore, AltStore or Sideloadly
(same Apple ID and bundle ID keeps your local files and settings).

## Offline behaviour

- The dock keeps controlling local Soloist while the backend is offline.
- Library/search actions need the backend and show an offline message instead
  of stale or fake data.
- Playback, device and settings changes made offline sync when the
  connection returns. A lost connection is shown with an amber Offline chip
  and retries with backoff.

## Limits to know about

- Spotify Premium and a personal Spotify developer app are required
  (Development Mode: owner Premium, up to five allowlisted users).
- Spotify Development Mode restricts some catalogue endpoints and hides
  non-owned playlist contents; Harmonia adapts instead of failing.
- Soloist only adds tracks to the queue, skips, and plays a chosen URI. It has
  no "remove from queue" or "jump to queue item".
- Windows visuals need Windows 11 (build 20348 or newer) and capture only
  Soloist's process tree (WASAPI process loopback). They pause with a reason
  when Soloist is not running; they never fall back to the whole system mix.
- Soloist builds expire after 90 days.
- Free-Apple-ID sideloads expire after 7 days (refresh to renew).
