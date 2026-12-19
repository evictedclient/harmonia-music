# Harmonia — setup and local development

Everything here works from a Windows PC. A Mac is not needed: the iOS app is
compiled by GitHub's macOS runners.

## 1. What you need

| Item | Notes |
| --- | --- |
| Windows 10/11 x64 | WebView2 is preinstalled on Windows 11 and current Windows 10. |
| Rust 1.85 or newer | `rustup` with the default `x86_64-pc-windows-msvc` toolchain. |
| Node.js 24 + npm | For the desktop UI. |
| Spotify Premium account | Needed for the Spotify developer app (Development Mode), Soloist playback and Connect control. |
| Spotify developer app | Created at <https://developer.spotify.com/dashboard> with your own Client ID and Secret. |
| Spotify Soloist | Your own download from Spotify + your own Soloist API key. Harmonia does not bundle it. |
| Harmonia backend | Local (`cargo run -p harmonia-backend`) or on an Oracle Cloud VM ([DEPLOYMENT.md](DEPLOYMENT.md)). |
| Optional: Docker Desktop | Only if you want to build/run the backend container locally. |

## 2. Create your Spotify developer app

1. Open <https://developer.spotify.com/dashboard> and choose **Create app**.
2. Name it (for example `Harmonia`), description "Personal music player".
3. Add the **Redirect URI** for the backend you will use:
   - Local backend: `http://127.0.0.1:8787/v1/auth/spotify/callback`
   - Deployed backend: `https://<your-domain>/v1/auth/spotify/callback`
   You can register both. They must match exactly, including scheme and port.
4. Select **Web API** as the API/SDK you plan to use. Save.
5. Copy the **Client ID** and **Client Secret** into your private `.env` only.
   Never put them in a `.env.example`, a commit, a chat or a screenshot.
6. Under **User Management**, add the Spotify accounts allowed to use the app
   (the owner plus up to four others). Every tester must be on this list.

### What Development Mode allows

New personal apps in 2026 have Premium-owner and five-user limits and a
reduced endpoint set. Harmonia is built for that surface:

- Search per type is capped at 10 results; the UI pages with `offset`.
- Batch fetches, Browse categories/new releases, artist top tracks, audio
  features/analysis, recommendations and other users' playlists are not used.
- Playlist contents are only returned for playlists you own or collaborate
  on. Other playlists still play via their Spotify URI; Harmonia says so on
  their page instead of inventing tracks.
- Fields such as `popularity`, `followers`, `email` and `product` are not
  required by any screen.

## 3. Configure and start the backend

From the repository root:

```powershell
copy .env.example .env
```

Edit `.env` (never commit it):

```dotenv
PUBLIC_URL=http://127.0.0.1:8787
SPOTIFY_CLIENT_ID=your_client_id_here
SPOTIFY_CLIENT_SECRET=your_client_secret_here
HARMONIA_MASTER_KEY=<32 random bytes, base64>
DATABASE_URL=sqlite://./data/harmonia.db
TRUST_PROXY=false
RUST_LOG=harmonia_backend=info,warn
```

Generate the master key with one of these commands:

```powershell
# Option A: OpenSSL (Git for Windows)
openssl rand -base64 32

# Option B: PowerShell using the cryptographic RNG
$bytes = New-Object byte[] 32
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
[Convert]::ToBase64String($bytes)
```

The backend accepts `HARMONIA_MASTER_KEY` only if it decodes to exactly 32
bytes. Keep a copy in your password manager. If it is lost, stored Spotify
tokens cannot be decrypted and every device must sign in with Spotify again.

Run the backend in its own terminal:

```powershell
cargo run -p harmonia-backend
```

Or run the container locally (Docker Desktop must be running):

```powershell
cd deploy
docker compose up -d --build
docker compose logs -f backend
```

Check it:

```powershell
curl.exe http://127.0.0.1:8787/healthz
curl.exe http://127.0.0.1:8787/v1/meta
```

`/v1/meta` should show `"protocol_version": 1` and
`"spotify_configured": true` when your Spotify credentials are valid. The
backend still starts without Spotify credentials so you can test health, but
sign-in returns "Spotify is not configured on this server."

## 4. Get Spotify Soloist and an API key

Harmonia does not include or redistribute Soloist archives. Spotify's
documentation forbids that, and each user needs their own key.

1. Generate a **Soloist API key** at
   <https://developer.spotify.com/dashboard/soloist> with a Premium account.
   Treat the key like a password: paste it only into Harmonia's Settings.
2. Download the **x86_64 Windows** archive from
   <https://developer.spotify.com/documentation/soloist/reference/downloads-and-updates>.
3. Extract `soloist.exe` somewhere private, for example
   `%LOCALAPPDATA%\Harmonia\soloist.exe`.
4. Soloist builds expire 90 days after their build date. Harmonia detects
   exit code `10` and tells you to download a newer build.

You do not need to start Soloist by hand. Harmonia starts it with:

```
soloist.exe -n "<device name>" -k "<your key>" --ws 127.0.0.1:0 -D "<data dir>" -C "<cache dir>"
```

The key is passed only as a process argument (Soloist has no config file or
environment variable for it) and stored in Windows Credential Manager.

## 5. Run the desktop app

### Development (live UI + Rust host)

```powershell
cd apps\desktop
npm ci
npm run tauri dev
```

This starts Vite on `http://127.0.0.1:1420`, compiles the Tauri host and opens
the Harmonia window. Use the window, not a browser, for real sign-in and
playback.

### Design preview without a backend

```powershell
cd apps\desktop
npm run dev
```

Open `http://127.0.0.1:1420` in a browser. Outside Tauri and only in dev mode,
the UI loads a local fixture bridge with sample music, covers, devices and a
synthetic visualiser so every screen can be reviewed. The production bundle
excludes it (`npm run build`; CI verifies this).

### Production build (Windows)

```powershell
cd apps\desktop
# Updater signing key is only needed for builds that should auto-update.
$env:TAURI_SIGNING_PRIVATE_KEY = Get-Content "$HOME\.tauri\harmonia-updater.key" -Raw
npm run tauri build
```

Outputs:

- `target/release/harmonia-desktop.exe` — portable executable
  (workspace target directory).
- `target/release/bundle/nsis/Harmonia_0.2.0_x64-setup.exe` — per-user NSIS
  installer, with a `.sig` updater signature when the signing key is set.

The GitHub **Windows desktop release** workflow builds the same artifacts,
signs the installer, generates `latest.json` with
`scripts/make-updater-manifest.mjs`, and attaches the installer, `.sig`,
`latest.json` and portable zip to a normal GitHub release. The app's updater
reads `https://github.com/evictedclient/harmonia-music/releases/latest/download/latest.json`,
so release tags must not be marked prerelease once auto-update is in use.

### Releasing an update

1. Bump the version everywhere: `Cargo.toml` `[workspace.package]`,
   `apps/desktop/package.json` and its lockfile, `apps/desktop/src-tauri/tauri.conf.json`,
   and `apps/ios/project.yml` (`MARKETING_VERSION`, plus increment
   `CURRENT_PROJECT_VERSION`).
2. For the updater signing key: keep the private key outside the repo (for
   this project it is `C:\Users\heema\.tauri\harmonia-updater.key`, backup kept
   in a password manager) and set its contents as GitHub Actions secret
   `TAURI_SIGNING_PRIVATE_KEY`. The matching public key lives in
   `tauri.conf.json` under `plugins.updater.pubkey`; never replace the key
   pair once users have installed an updater-enabled build, or they cannot
   verify future updates. To generate a new pair for a fresh project, run
   `npm run tauri signer generate -- -w "$HOME/.tauri/harmonia-updater.key"`
   from `apps/desktop`.
3. Commit, tag with the matching `vX.Y.Z`, and push the tag. The iOS workflow
   builds the unsigned IPA and the Windows workflow builds the signed installer
   plus `latest.json`; both refuse a tag that does not match their configured
   version. Do not mark the release prerelease if the desktop app should see it.
4. Users on v0.2.0 or newer install the desktop update automatically. iPhone
   users open Settings → Updates and reinstall the new IPA with their sideload
   tool.

## 6. First-run walkthrough

1. **Sign in.** Enter your backend URL (`http://127.0.0.1:8787` locally).
   Press **Continue with Spotify**. Harmonia opens the backend's browser page
   with a short code. Press **Continue with Spotify** there, approve access,
   then return to Harmonia; it detects approval automatically. Close the
   browser tab. The code expires after 10 minutes.
2. **Soloist.** Open Settings → Soloist. Choose `soloist.exe`, paste your
   API key, keep or change the Connect device name (default
   `Harmonia on <PC name>`) and press **Save setup**. Harmonia starts Soloist
   and shows "Running" with a local socket port.
3. **Authorize Soloist in Spotify.** Open the official Spotify app on the
   same network, choose the Harmonia Soloist device in the device picker, and
   play something once. Soloist stores its Connect session and reuses it on
   later launches. Pick it as the device on this PC.
4. **Play.** Search or open a playlist in Harmonia. Press Play. The Resonance
   stage shows live visuals captured from the default Windows output.
5. **Pair your iPhone.** Open Devices → Link your phone. The QR code is valid
   for 2 minutes and works once. Scan it in Harmonia on iOS ([SIDELOADING.md](SIDELOADING.md)).
6. **Remote and phone playback.** Once linked, the phone shows "Studio PC"
   (your device name) and can control play, pause, seek, volume, shuffle,
   repeat, queue insertion and track selection over Harmonia's WebSocket.
   To play Spotify on the iPhone, choose **Play from → This iPhone** (or tap
   a Spotify song on the phone): Harmonia stops Soloist on the PC and opens
   the official Spotify app on the phone. No Spotify Connect is used on the
   iPhone. Choosing the PC again restarts Soloist.

## 7. Where files live

| Path | Contents |
| --- | --- |
| `%APPDATA%\app.harmonia.desktop\settings.json` | Backend URL, synced preferences, Soloist executable path and device name. No secrets. |
| `%LOCALAPPDATA%\app.harmonia.desktop\soloist\` | Soloist data (Connect session) and playback cache. Removing it resets the Soloist login. |
| Windows Credential Manager → `harmonia-desktop` | Device session tokens and Soloist API key. |
| `data/harmonia.db` (local backend) | Accounts, encrypted Spotify tokens, hashed device/pairing tokens, sync state, history. |
| Backend `.env` | Spotify credentials and master key. Never commit. |

## 8. Tests and checks

```powershell
# All library/backend tests (fast, no Tauri build)
cargo test -p harmonia-protocol -p harmonia-core -p harmonia-audio -p harmonia-ffi -p harmonia-spotify -p harmonia-backend

# Desktop host compile check (needs the UI bundle first)
cd apps\desktop; npm run build; cd ..\..
cargo check -p harmonia-desktop

# Real process-loopback smoke test (~1.5 s, needs an audio output device)
# Pass the PID of the process tree to capture (for example Soloist).
cargo run -p harmonia-audio --example loopback_smoke -- <pid>
```

GitHub Actions runs the Rust tests on Linux and Windows, checks the desktop
UI bundle, compiles the Tauri host, builds the iOS IPA on macOS and publishes
the backend container image. See [`.github/workflows`](../.github/workflows).
The desktop release workflow verifies the updater signature exists and builds
`artifacts/latest.json` from the `.sig` file; you can test the manifest script
locally with `node scripts/make-updater-manifest.mjs` after setting `TAG`,
`INSTALLER_PATH`, `SIG_PATH` and `GITHUB_REPOSITORY`.

## 9. Troubleshooting

| Symptom | Fix |
| --- | --- |
| "Spotify is not configured on this server" | Fill `SPOTIFY_CLIENT_ID`, `SPOTIFY_CLIENT_SECRET`, `HARMONIA_MASTER_KEY` in `.env`, set `PUBLIC_URL` exactly, restart the backend. |
| Spotify says redirect URI is invalid | It must match `https://<domain>/v1/auth/spotify/callback` (or `http://127.0.0.1:8787/v1/auth/spotify/callback`) character for character. |
| Sign-in page says code expired | Codes last 10 minutes and work once. Press Continue with Spotify again for a new code. |
| Soloist exits with code 10 | Your Soloist build is older than 90 days. Download a newer build, replace the exe and start Soloist again. |
| Soloist does not show in Spotify | Use the same Wi-Fi/LAN, allow Soloist through Windows Firewall on private networks, and check Soloist state is Running. Then pick the device in the Spotify app once. |
| No visuals, playback works | Audio capture is unavailable on that output. Check Windows sound output, keep playback running, or reopen Stage. Harmonia shows a plain reason and never stops playback. |
| `cargo test` fails to lock / missing dependency | Run `cargo fetch`; make sure you are on stable Rust ≥ 1.85. |
| iOS app expired after 7 days | Free Apple IDs expire. Refresh/re-sign with SideStore, AltStore or Sideloadly using the same Apple ID and bundle ID. |
