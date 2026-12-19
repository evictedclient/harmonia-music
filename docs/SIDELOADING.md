# Harmonia on iPhone — build, download and sideload

Harmonia's iOS app is compiled on a GitHub-hosted macOS runner into an
**unsigned `.ipa`**. You install it with SideStore, AltStore or Sideloadly,
which re-sign it locally with your own free Apple ID. No Mac, paid Apple
Developer membership, TestFlight or App Store Connect is required.

Free Apple ID limits (set by Apple, not Harmonia):

- A signature expires after **7 days**; refresh/re-sign to keep using the app.
- Up to **3** sideloaded apps and **10** new App IDs per week per device.
- No push notifications, iCloud or other paid capabilities. Harmonia does not
  request any of them.

## 1. Get the IPA

### Option A — download the prebuilt unsigned IPA (recommended)

1. Open <https://github.com/evictedclient/harmonia-music/releases>.
2. Download `Harmonia-<version>-unsigned.ipa` from the latest release (for
   example `Harmonia-0.2.0-unsigned.ipa`).
3. On Windows, verify the archive structure (PowerShell can expand it, or use
   Git Bash):

   ```bash
   unzip -l Harmonia-0.2.0-unsigned.ipa | head
   ```

   It must contain `Payload/Harmonia.app/…`, including `Harmonia`,
   `Info.plist`, the font files and `Assets.car`.

The IPA is intentionally **not signed**. SideStore/AltStore/Sideloadly add
your signature when installing. New releases also appear in the app under
Settings → Updates, which checks GitHub for a newer version and opens the
release page or IPA download. Because iOS does not let a sideloaded app
replace itself, download the new IPA and install it over the existing app
with the same Apple ID and bundle ID; local files and settings stay on the
device. Delete the old app first only if your sideload tool refuses an
in-place upgrade.

### Option B — build it yourself in GitHub Actions

1. Push your changes (or open the repository on GitHub).
2. Go to **Actions → iOS unsigned IPA → Run workflow** and choose your branch.
3. Wait for the macOS job to finish (about 5–10 minutes). It:
   - installs the `aarch64-apple-ios` Rust target and builds
     `libharmonia_ffi.a` from `crates/harmonia-ffi`;
   - installs XcodeGen and generates `Harmonia.xcodeproj` from
     `apps/ios/project.yml`;
   - runs `xcodebuild` for `iphoneos` with `CODE_SIGNING_ALLOWED=NO`;
   - packs `Payload/Harmonia.app` into `Harmonia-unsigned.ipa` and uploads
     the `harmonia-ios-unsigned-ipa` artifact (kept for 90 days).
4. Download the artifact zip from the run summary and unzip it to get the
   `.ipa`. Pushing a tag like `v0.2.0` also attaches the IPA to the GitHub
   Release automatically (a normal release, not a prerelease, so the desktop
   updater can find `latest.json`).

The workflow file is `.github/workflows/ios.yml`. It needs no Apple
certificates, provisioning profiles or repository secrets.

## 2. Before you install

- On the iPhone, connect to the same network as your Harmonia backend (or any
  network if your backend uses a public HTTPS domain).
- Make sure the desktop is signed in and has created a pairing QR under
  **Devices → Link your phone** when you are ready to pair. QR links expire
  after 2 minutes and work once; you can generate a new one at any time.
- Keep your Harmonia backend reachable from the phone over HTTPS for remote
  control and sync. A custom backend URL can also be entered for the Spotify
  sign-in fallback; `http://localhost` only works if the backend runs on the
  phone (it normally does not).

## 3. Install with SideStore

SideStore runs mostly on the device itself and refreshes apps over a local VPN
connection.

1. Install SideStore on your iPhone by following the current guide at
   <https://docs.sidestore.io> (you need a computer once for the initial
   install and an Apple ID).
2. On the iPhone, open **SideStore → My Apps → +** and choose the
   `Harmonia-unsigned.ipa` file (save it in Files first).
3. Sign in with your Apple ID when asked. Use the default bundle ID
   `app.harmonia.ios` unless it conflicts with an app you already signed.
4. Wait for signing and installation to finish. If iOS asks you to trust the
   developer, follow SideStore's prompt (**Settings → General → VPN & Device
   Management** and enable the developer mode/trust as instructed).
5. Refresh before 7 days: SideStore can refresh in the background when its
   VPN and background refresh are enabled, or refresh manually under **My
   Apps**.

## 4. Install with AltStore

1. On Windows, install **iTunes** and **iCloud** from Apple's website (not the
   Microsoft Store versions), then install **AltServer** from
   <https://altstore.io>.
2. Connect the iPhone by USB, trust the computer, and run AltServer →
   **Install AltStore → your iPhone**. Enter your Apple ID.
3. On the iPhone, enable **Settings → Privacy & Security → Developer Mode**
   and trust the developer profile if prompted (iOS 16+).
4. Put `Harmonia-unsigned.ipa` on the phone (AirDrop, iCloud Drive or Files).
5. Open **AltStore → My Apps → +** and select the IPA. Sign in with the same
   Apple ID.
6. Keep your PC running AltServer on the same Wi-Fi for background refresh,
   or refresh manually before 7 days.

## 5. Install with Sideloadly (Windows)

1. Install the **non-Microsoft-Store** iTunes and iCloud from Apple, then
   install Sideloadly from <https://sideloadly.io>.
2. Connect and unlock the iPhone; trust this computer.
3. Open Sideloadly, drag `Harmonia-unsigned.ipa` into the IPA field, enter
   your Apple ID, and press **Start**.
4. Enter your Apple ID password (and 2FA code if asked). Sideloadly signs and
   installs Harmonia.
5. On the iPhone, if the app does not open, trust your Apple ID under
   **Settings → General → VPN & Device Management** (and enable Developer
   Mode on iOS 16+ if required).
6. To re-sign after 7 days, run Sideloadly again with the same Apple ID and
   bundle ID; your data is kept.

## 6. First launch and pairing

1. Open Harmonia. The welcome screen offers **Scan desktop QR** and **Sign in
   with Spotify** (fallback).
2. Tap **Scan desktop QR** and allow camera access. Point it at the QR code in
   Harmonia on the desktop (**Devices → Link your phone**).
3. The scanned link is validated by the Rust core (`harmonia_pairing_parse`),
   then the app calls `POST /v1/pairing/claim` with a one-time secret. On
   success the phone receives its own device tokens (stored in the Keychain)
   and connects to the backend WebSocket. No token or password ever travels
   in the QR code.
4. If the camera is unavailable, tap **Paste link** and paste the
   `harmonia://pair?...` text. If you want to sign in without the desktop,
   enter the backend URL and use **Sign in with Spotify**
   (`ASWebAuthenticationSession`, redirect `harmonia://auth/callback`).

## 7. After pairing

- Home, Search and Library load through your backend. If Spotify is not
  linked yet, sign in with Spotify from the sign-in screen or desktop first.
- On the Now Playing screen, choose **Play from**:
  - **Your PC** — the phone remote-controls Soloist over WebSocket.
  - **This iPhone** — Spotify songs open in the official Spotify app on the
    phone. Harmonia stops Soloist on the PC so mobile Spotify does not connect
    back to the desktop. This needs Spotify Premium and the Spotify app
    installed and signed in. Harmonia does not use Spotify Connect for this.
  - **Harmonia library** — server songs play with visuals baked on upload.
  - **Local files** — audio you own plays inside Harmonia with live FFT
    visuals and works offline.
- iOS does not allow one app to capture another app's audio. Live FFT
  visuals therefore run for local files; Spotify playback in its own app
  stays ambient.

## 8. Verification and troubleshooting

| Symptom | Check |
| --- | --- |
| "Untrusted Developer" or app won't open | Trust your Apple ID under Settings → General → VPN & Device Management; enable Developer Mode on iOS 16+. |
| App expires after 7 days | Expected for free Apple IDs. Refresh with SideStore/AltStore or re-run Sideloadly using the same Apple ID and bundle ID. |
| Installation fails: App ID limit | Free accounts allow 3 active sideloaded apps and 10 App IDs per week. Remove an app or wait. |
| QR code rejected | It expires after 2 minutes and works once. Generate a new QR. Use Copy link → Paste link if the camera is blocked. |
| Paired but no library | The backend account needs an active Spotify link. Sign in with Spotify on the desktop or via the phone fallback. |
| Spotify plays on the PC instead of the iPhone | Open Harmonia on the PC: Soloist must stop when This iPhone is chosen (sync on). In the iPhone app, tap **Open Spotify** or a Spotify song, which selects This iPhone first. Install and sign in to the official Spotify app; Spotify Premium is required. |
| Backend unreachable | The phone needs HTTPS access to your backend. Check `https://<domain>/healthz` in Safari; local HTTP is only allowed for localhost. |
| Layout or font looks wrong | The app bundles Syne and Manrope. If you changed fonts, make sure they are listed in `Info.plist` UIAppFonts and copied as resources. |

## 9. What changed from a "normal" iOS project

- No code signing identities or provisioning profiles are configured in the
  repository. CI only compiles and packs the unsigned app.
- `Info.plist` declares only privacy strings, the `harmonia://` URL scheme,
  `UIBackgroundModes: [audio]` for local playback and `NSAllowsLocalNetworking`
  for local backends. There are no paid entitlements.
- The app links a Rust static library for QR parsing, playback position,
  queue logic and the FFT analyser. That is what the macOS runner builds
  before Xcode.
- The Xcode project is generated from `apps/ios/project.yml` with XcodeGen;
  no `.xcodeproj` is committed, so merge conflicts are rare.
