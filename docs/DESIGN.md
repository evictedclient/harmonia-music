# Harmonia — design system

Design direction: **Tide-line instrument**. Harmonia feels like a late-night
coastal radio room: a tuned instrument panel lit by a warm signal lamp, with a
living spectral tide behind the record sleeve.

## Design plan (before code)

**Color** — the base is marine ink, never neutral black. Shell-white carries
text. Lantern-gold is the single action color; coral marks live/affection
(hearts, on-air); tidal mint marks connection/sync; orchid is reserved for
visualiser palettes and selection glints.

| Token | Hex | Role |
| --- | --- | --- |
| `--abyss` | `#06141B` | app background, deepest layer |
| `--harbour` | `#0B2029` | rail, dock, stage surface |
| `--shoal` | `#12313C` | raised controls, hover, selected rows |
| `--shell` | `#F4EDDF` | primary text, icons on dark |
| `--fog` | `#8FA9B0` | secondary text, timestamps, metadata |
| `--lantern` | `#F3C969` | primary action, active progress, focus ring |
| `--coral` | `#FF7E6B` | liked, live/on-air, destructive highlight |
| `--tidal` | `#62E0CF` | online/synced, success |
| `--violet` | `#B8A1FF` | stage accents, visualiser palette "orchid" |
| `--line` | `rgba(244,237,223,.09)` | hairlines and dividers |
| `--danger` | `#FF6B7A` | errors |

Visualiser palettes (3 stops each):
- lantern: `#F3C969 → #FF9B6B → #F4EDDF`
- tidal: `#62E0CF → #4AA8C9 → #DCFFF8`
- orchid: `#B8A1FF → #F09AE0 → #FFE8FA`
- coral: `#FF7E6B → #FFB56B → #FFE7D6`
- mono: `#F4EDDF → #A9B9BE → #6D7F85`

**Type** — two families, clear roles:
- **Syne** (700/800): display and identity — wordmark, page headlines,
  playlist/album/artist titles, big numbers. Tight tracking (-0.03em on large
  sizes), generous size contrast (48–72 px desktop, 34–40 px mobile).
- **Manrope** (400/500/600/700): every UI control, list, body, metadata.
  Tabular numerals for times (`font-variant-numeric: tabular-nums`).
- No all-caps eyebrows. No letter-spaced kicker labels. No third family.

**Layout** — one stable frame, three regions plus a persistent transport dock:
```
┌──────────────┬──────────────────────────────────────────┬──────────────────────┐
│ Harmonia     │ ‹ ›   Search…                 Synced  ●  │  Resonance stage  ⤢  │
│              ├──────────────────────────────────────────┤                      │
│ Home         │  Good evening.                           │  ┌────────────────┐  │
│ Search       │  Pick up where you left off.             │  │ art + live     │  │
│ Library      │                                          │  │ visualiser     │  │
│ Liked songs  │  recent sleeves (large, edge-to-edge)    │  └────────────────┘  │
│              │  playlist list / track rows              │  Song     Artist     │
│ Your playlists                                          │  [mode] [palette]    │
│  …           │                                          │  Up next             │
│ Devices ●    │                                          │                      │
├──────────────┴──────────────────────────────────────────┴──────────────────────┤
│ art  Song / Artist  ♥   ⤨ ⏮ ▶ ⏭ ⤯   0:42 ━━━━━●───── 3:30   ▮  ≡  🔊 ────     │
└────────────────────────────────────────────────────────────────────────────────┘
```
- Window chrome: Windows draws its own 36 px title bar (`--title-h`) above
  the frame: brand mark + wordmark left, minimise / maximise-restore / close
  right, drag region across the bar. The frame is rounded (`--window-radius`
  8 px; DWM rounds native corners on Windows 11; 0 when maximised) and uses
  the abyss/harbour background so the bar and app share one colour. The bar
  sits above every overlay; overlays and drawers start below it.
- Rail: 244 px, `--abyss` to `--harbour` vertical fade, hairline right border.
  Collapses to 72 px icon rail; below 900 px it becomes a left drawer.
- Content: max readable width ~1040 px, 32–44 px side padding. Align left.
- Stage: 360–420 px, hairline left border, only shown ≥ 1160 px; toggled from
  the top bar; has its own expand action to a full-window "Stage" overlay.
- Dock: 86 px, hairline top border, `--harbour`. Always visible while signed
  in. On narrow web widths it becomes a 64 px mini-player that opens the
  full player sheet.
- Spacing scale: 4, 8, 12, 16, 24, 32, 48, 64, 80. Radii: cover art 6 px,
  stage viewport 22 px, controls 999 px or 10 px; no card grid.

**Background behaviour.** Closing the window hides it to the system tray;
Harmonia, Soloist and the sync connection keep running so playback, phone
remote control and visualiser relay continue. Local loopback capture pauses
while the window is hidden unless a phone watcher is active, and restarts
when the window returns. Left-clicking the tray icon (or launching Harmonia
again) restores the existing window; its menu has Open Harmonia, Play / Pause
and Quit Harmonia. Quit uses the normal app exit path, which stops Soloist and
audio capture.

**The memorable element — the Resonance stage.** The visualiser is not a
widget in a card. It is the living surface of the Now Playing panel: a tall
"porthole" with a deep marine gradient, the album sleeve floating in front of
it (square, 6 px radius, subtle edge highlight, soft reflected glow), and
spectral light moving behind it. A compact mode/palette row sits under the
title, never inside the canvas. In expanded Stage mode the canvas fills the
window and the art, title and controls sit over a quiet lower gradient.

**Principles**
- One bold element (the stage); everything else stays quiet and disciplined.
- Structure with alignment, scale and hairlines, not boxes around everything.
- Cover art is typography's partner: large, uncropped square, no busy overlay.
- Motion answers actions and playback. No per-card fade-up on scroll. One
  480 ms page-enter (opacity + 12 px rise). Hover 120 ms. Respect
  `prefers-reduced-motion` and the `appearance.reduce_motion` setting.
- Copy is plain and specific. "Nothing is playing yet." / "Choose something
  from your library." / "Your phone is playing." No exclamation marks, no
  filler verbs like "unleash" or "dive into".

**Review against generic defaults**
- Rejected: cream + terracotta editorial, near-black + acid-green, bento
  card grids, glassmorphism overlays, "01/02/03" numbered steps, monospace
  meta labels, middle-dot meta strings, gradient washes on buttons.
- Kept from cliché only where it serves function: keyboard focus rings,
  reduced motion, accessible contrast.

## Desktop UI requirements

### Navigation
- Rail top: wordmark "Harmonia" in Syne 800 (24 px) with a small tide-glyph
  mark built in SVG. Navigation items: Home, Search, Library, Liked songs
  (opens liked tracks list / library tab), Devices (opens device sheet with
  QR pairing, linked devices, Connect devices, handoff). Active item gets a
  3 px lantern bar on the left and shell text; inactive items are fog and
  turn shell on hover.
- "Your playlists" section lists user playlists (scrolls independently, max
  width with ellipsis). Selecting opens the playlist page.
- Rail footer: connection status chip (tidal dot "Synced" / amber "Offline" /
  coral "Not signed in") and button "Sign in" or current account.

### Top bar
- Back/forward history buttons (disabled state clear), search input with `/`
  shortcut and placeholder "Search songs, albums, artists, playlists".
  Enter navigates to full Search page. `Ctrl/Cmd+K` also focuses search.
- Right: playback-device picker while synced, **Synced / Unsynced** button
  (sync mode), Online/Offline connection chip, "Stage" toggle, account button
  (opens small menu: Spotify profile, Devices, Settings, Sign out).

### Pages
- **Home:** Syne headline "Good evening." / "Good afternoon." / "Good morning."
  with subline "Pick up where you left off." On deck: recent tracks as a
  horizontal row of sleeves (play button on hover/selected); playlists and
  saved albums as shelves; top tracks as a clean 5-row list. Sections whose
  data Spotify refused show nothing rather than broken placeholders. Loading
  uses skeleton sleeves with a quiet pulse (no spinners). Empty state offers
  "Open library" and "Search Spotify".
- **Search:** inline query, category tabs (All, Songs, Albums, Artists,
  Playlists). Results appear in shelves/lists; "Load more" when next_offset
  exists. Clicking a track plays it immediately on the active player (or
  queues it if nothing is active — state clearly). Album/artist/playlist open
  their pages. Save/favourite toggles call library endpoints.
- **Library:** segmented tabs: Playlists, Liked songs, Albums, Artists.
  Create playlist button opens a small dialog (name, description, public
  toggle). Playlist detail page: large editorial header (cover 208 px, Syne
  title, owner line, Play button, Shuffle button, Add-to-queue/Edit actions);
  track list with index/cover/title/artist/album/duration/heart/more menu.
  Owned playlists support remove item and reorder via up/down menu actions
  (calls reorder endpoint). Non-owned playlists with unavailable items show
  a clear note and still offer Play and Shuffle via URI.
- **Album page:** header with cover, title, artists, year, track count, Play
  and Save buttons; track list.
- **Artist page:** wide header with image tinted by abyss gradient, name,
  genres, Play/Shuffle buttons; album shelf; no "top tracks" because the
  endpoint is unavailable in Development Mode apps.
- **Liked songs:** list of liked tracks with Play all / Shuffle, heart toggle
  removes with undo toast.
- **Devices sheet:** two sections. "Link your phone" shows the pairing QR,
  expiry countdown, the link text + "Copy link" fallback and Cancel. When
  claimed, a success line names the device. "Your devices" lists devices with
  online state, platform icon and Unlink action. "Spotify Connect" lists
  speakers/phones/Soloist from `/v1/playback/connect-devices` with a "Move
  playback here" button (handoff). If backend not signed in, shows sign-in.
- **Settings:** modal/route with sections: Playback (launch Soloist, seek
  step, volume step), Visualiser (mode, palette, sensitivity, smoothing,
  mirror), Appearance (reduce motion, collapse rail), Soloist setup (status,
  binary picker + API key input, save/start/stop, link "Get Soloist and API
  key" opening the official docs; expiry warning), Account (backend URL,
  devices, sign out). Never display saved keys; password fields are write-only.
- **Sign-in screen:** before backend sign-in show a calm panel with backend
  URL field (default `http://127.0.0.1:8787` in dev, empty otherwise with
  placeholder `https://music.example.com`), "Continue with Spotify" (starts
  device flow, shows code + "Open sign-in page" link) and a short note that
  Spotify Premium and a personal Spotify developer app are required. No fake
  "Continue with Google" etc.

### Player dock
- Left: 48 px cover, title (link to album), artist line, heart toggle.
- Center: shuffle, previous, play/pause (44 px lantern circle with abyss
  icon), next, repeat. Below, if space: progress row with elapsed, slider
  (lantern filled track, shell thumb, 2 px), duration. While playing, three
  tiny bars animate near the title or in the visualiser toggle.
- Right: visualiser icon button (toggles stage canvas emission/active),
  lyrics button (toggles the lyrics card, `L`), queue button (opens queue
  drawer), volume popover/slider (mute toggle), device chip showing current
  owner ("Studio PC" / "iPhone").
- Queue drawer (overlay from right, 360 px): Now playing, Up next (Soloist
  queue plus local queue), each row has play/add-to-queue; Previous list in a
  quiet disclosure. If owner is remote, queue comes from snapshot.
- Lyrics card (stage sidebar and full Stage overlay): header with lyrics
  icon, "Lyrics", mode tag ("Synced" / "Plain text") and source "LRCLIB",
  plus a close X. The sidebar card replaces the visualiser controls and queue
  while open; the overlay card replaces the queue card. Synced lines are
  full-width text buttons (Syne 600, 14.5 px, fog); past lines dim to 0.4
  opacity and the active line is lantern-bright 700. The active line stays
  centred with smooth scroll (instant with reduced motion) and a line click
  seeks to it. Plain lyrics show as paragraphs; other states: loading skeleton
  "Finding lyrics for “…”.", "This track is instrumental.", "No lyrics found
  for this song." (with **Try again**), or an error with **Try again**.
- Keyboard shortcuts: Space play/pause, ←/→ seek ±5 s (Shift ±15 s), ↑/↓
  volume ±5, M mute, S shuffle, R repeat cycle, F heart, L lyrics, Q queue,
  V stage, / search, Esc closes overlays, then lyrics when no overlay is
  open. Do not fire when typing in inputs.

### States
- Offline/WS disconnected: amber chip "Offline"; playback controls still
  work locally via Soloist and queued actions are not faked; banners explain
  that sync resumes on reconnect.
- Soloist not configured: dock still renders library but play shows toast
  "Set up Soloist in Settings to play on this PC." Opening Settings scrolls
  to Soloist. Playing to another Connect device via Devices still works.
- Remote owner: dock header/chip "Playing on iPhone"; commands send to that
  device; seek/volume controls remain enabled. If ack fails show a toast.
- Errors: inline, specific, dismissible; never alert().

### Visualiser renderer (`src/visualizer.ts`)
- Input: `SpectrumFrame { bands: number[64], waveform: number[128], rms,
  peak, beat, energy, sample_rate }` at ~30 fps. Canvas interpolates toward
  target values every animation frame; decay handled in shader logic
  (renderer): `value += (target - value) * (1 - smoothing*0.92)`. Beat triggers
  a decaying pulse value.
- Loudness normalisation happens in the Rust analyser before the FFT and
  waveform: each non-silent window is gained toward a fixed RMS target
  (clamped, with a near-silence gate); raw `rms`/`peak` stay unscaled for the
  live threshold. Desktop and iPhone renderers both scale the synced
  sensitivity setting by 3×, so bars move by the same amount at any Soloist
  volume and mirror the same frame on the phone.
- Modes: `spectrum`, `bloom`, `ribbon`, `drift`, `horizon` as described above.
- Palettes: five listed above. Render on `CanvasRenderingContext2D` with DPR
  capped at 2, capped particle counts (area based), no shadowBlur cascades on
  many elements (use gradients/additive fills), pause animation when
  `document.hidden` or when no canvas is visible. When data is absent (not
  playing), render a slow ambient idle state at reduced amplitude; when
  capture fails, show a labelled static/ambient state.
- Idle/no data is not "fake spectrum": use a slow, clearly non-audio ambient
  wave. `reactive` label in stage footer: "Live from the song" while
  Soloist audio above the signal threshold has arrived within the last 1.2 s,
  "Ambient" otherwise.
- Mirror toggle reflects spectrum/bloom/ribbon around the vertical centre.

### Responsive
- ≥ 1160 px: rail + content + stage.
- 900–1159 px: rail + content; stage toggled as overlay.
- < 900 px: rail becomes drawer behind menu button; dock condenses.
- < 600 px: content single column, shelves scroll horizontally, dock becomes
  mini-player; player sheet opens from dock tap. No horizontal page overflow.

### Accessibility
- Visible `:focus-visible` outlines (2 px lantern, 2 px offset).
- Icons have `aria-label`; active toggles use `aria-pressed`.
- Text contrast ≥ 4.5:1 for body on abyss/harbour; fog is for secondary text
  at ≥ 14 px; never use fog for disabled essential info.
- Sliders use native range inputs styled consistently, with aria-valuetext.
- Motion respects `prefers-reduced-motion` and settings.reduce_motion.

## iOS design notes

The SwiftUI app mirrors the same tokens and type (Syne + Manrope bundled).
- Background abyss; cards absent; sections separated by hairlines.
- Tab bar: Home, Search, Library, Devices (custom harbour bar with hairline).
- Mini-player floats above the tab bar (48 px cover, title, play/pause, tap
  opens Now Playing sheet).
- Now Playing: full-height abyss, large artwork (rounded 10 px) with soft
  coloured glow, Syne title, artist, interactive seek slider, transport with
  lantern play circle, volume (when the playback snapshot has volume), queue button,
  visualiser panel with mode/palette controls and an explicit source badge:
  "Live from <PC name>" when PC-owned playback frames are relayed, "Live FFT ·
  local file" for local files, "Waiting for PC visuals" while the PC is
  silent/offline, or "Ambient visual" when the iPhone itself owns Spotify
  playback (iOS does not allow capturing another app's audio). The stage is a Swift port of the
  desktop engine and painter, so the five modes, palettes, smoothing, beat
  pulse, mirror and reduced-motion behaviour match the PC.
- Now Playing top bar has a speech-bubble lyrics button. The Lyrics card
  replaces the visualiser controls and Up next while open: header "Lyrics",
  optional "Synced" / "Plain text" tag, "LRCLIB" source and close X; synced
  lines are tappable (Syne 15 px lantern for the active line, Manrope 14 px
  fog for past lines and shell for upcoming lines), auto-scroll to the active
  line and seek to the tapped line. Plain lyrics appear in a scroll view;
  loading skeleton, instrumental, not-found + Try again, error + Try again and
  nothing-playing states match the copy deck below. Motion is instant when
  Reduce Motion is on.
- System Now Playing (Lock Screen, Control Center, Dynamic Island) shows
  title, artist, album, cover art and progress for local files, server songs
  and PC-owned playback; its transport and seek commands use the same paths as
  the in-app controls. When Spotify plays in its own app on the iPhone, that
  app owns the Lock Screen controls.
- Pairing sheet: camera view with a 240 px rounded viewfinder, lantern corner
  brackets, torch toggle, "Paste link" fallback, plain instructions.
- Playback target sheet: local-files row, an official **Spotify app** section
  (Use this iPhone / Open Spotify) and the same **Play from** device picker as
  the sync bar. No Spotify Connect device list, polling or handoff buttons.
- Now Playing starts with a compact sync bar: a lantern **Synced** pill (tap
  to unsync; shoal **Unsynced** pill otherwise), a short mode hint, and while
  synced a "Play from" row of device chips (This iPhone / PC name, selected
  chip in lantern). The Devices tab repeats the toggle and device list in its
  sync card. A Spotify song, album, playlist or artist tapped on the iPhone
  selects This iPhone, stops Soloist on the PC and opens in the official
  Spotify app on the phone (no Spotify Connect, no upload required). When This
  iPhone is chosen and nothing is playing in Harmonia, Now Playing shows a
  short "Spotify plays on this iPhone" state with an **Open Spotify** button.
- Library and Devices link to **Harmonia library** (server songs): a gradient
  header card with a "Baked visuals from your server" badge, Upload songs /
  Play all buttons, rows with title, artist, album · format, duration and a
  delete button (asks to confirm first). Now Playing shows "Baked visuals ·
  Harmonia library" when baked frames play, "Loading baked visuals…" while
  they load and "Ambient visual" if they cannot load; unsynced devices show
  no remote-owner hint.
- Touch targets ≥ 44 px. No hover-dependent controls. Dynamic Type for body.

## Copy deck (use these, adapt case)

- Empty home: "Nothing here yet." / "Sign in to Spotify or save something to
  your library, then come back."
- Empty search: "Search your Spotify library and the full catalogue." /
  "No matches for “…”."
- Empty queue: "The queue is empty." / "Add a track and it will play next."
- Nothing playing: "Nothing is playing yet." / "Choose something from your
  library, or play from your phone."
- Soloist missing: "Soloist is not set up." / "Add your Soloist executable and
  API key in Settings to play on this PC."
- Soloist expired: "This Soloist build has expired." / "Download a new build
  from Spotify and restart Soloist."
- Pairing: "Scan with Harmonia on your iPhone" / "Open Harmonia, tap Pair,
  and point the camera here." / "This code works once and expires in 2:00."
- Pairing success: "iPhone linked." / "It can now control this PC and hand
  playback over."
- Visuals unavailable: "Visuals are paused." / "Audio capture is not
  available on this output. Playback is unaffected."
- iOS Spotify visualiser: "Ambient visual" / "iOS does not allow apps to
  capture Spotify audio. Local files show live FFT visuals, and PC playback
  mirrors live visuals from the desktop app."
- Connection safety: "Sign out this PC?" / "Playback will pause and this PC
  will be signed out. Your iPhone and other devices stay signed in. Pair this
  PC again to reconnect." iOS uses "Sign out this iPhone?" with matching
  wording. Devices keep independent sign-ins, so another device row has no
  sign-out button.
- Updates: desktop "Install and restart" / "Check for updates"; iOS "Open
  release page" / "Download IPA" with the note that sideloaded apps cannot
  replace themselves.
- Offline: "Offline" / "Changes will sync when the connection returns."
- Lyrics: "Lyrics" / "Synced" / "Plain text" / "Finding lyrics for “…”…" /
  "This track is instrumental." / "There are no words to show for this
  song." / "No lyrics found for this song." / "LRCLIB may not have this
  track yet. Try again later." / "Lyrics are not available right now." /
  "Try again" / "Nothing is playing yet." / "Play a song and its lyrics will
  appear here."
