# Harmonia — security model

Harmonia is a self-hosted personal music ecosystem. You run the backend, you
own the Spotify developer app, and your devices talk to that backend over
HTTPS. This document lists what is protected, how, and what remains outside
the boundary.

## Assets

- Spotify access and refresh tokens (backend database, encrypted at rest).
- Spotify client secret and `HARMONIA_MASTER_KEY` (backend environment only).
- Harmonia device access and refresh tokens (clients + hashed in backend DB).
- Short-lived pairing secrets, device codes and mobile exchange codes.
- Soloist API key and Soloist's own Spotify Connect session (desktop).
- Playback state, queue, settings and listening history.
- iOS local audio files and Keychain session (phone).

## Trust boundaries

In Docker Compose, only the backend container receives `.env` (including the
Spotify client secret and vault master key). The Caddy container receives only
`HARMONIA_DOMAIN` and `ACME_EMAIL`.

| Boundary | Transport | Authentication |
| --- | --- | --- |
| Desktop / iPhone → backend | HTTPS + WSS via Caddy | `Authorization: Bearer hmn_at_…` header |
| Backend → Spotify | HTTPS | Spotify OAuth tokens (server-side only) |
| Desktop host ↔ desktop UI | Tauri IPC (local) | Tauri capabilities, no remote content |
| Desktop host → Soloist | loopback WebSocket `127.0.0.1:<random>` | none (Soloist limitation; loopback only) |
| Browser → backend sign-in page | HTTPS | OAuth state + PKCE, one-time device code |

## Controls implemented

### Accounts, devices and tokens
- Device tokens are 256-bit random values with a type prefix (`hmn_at_`,
  `hmn_rt_`). Only SHA-256 hashes are stored. Access tokens last 1 hour;
  refresh tokens last 30 days and rotate on every refresh.
- Presenting an already-rotated refresh token revokes every token for that
  device and closes its WebSocket (reuse detection).
- Every HTTP token check verifies token revocation, device revocation and expiry.
  Established WebSockets re-check the token, device revocation and expiry on
  every inbound message and on a one-second sweep; a failed check sends close
  code `1008` and ends the connection.
- Logout/revoking a device removes all its tokens and drops its live sockets.
- Sign-in needs a browser device code: 10-minute TTL, high-entropy
  `device_code` (stored hashed), short human `user_code` (rate-limited poll).
- All API actions and WebSocket subscriptions are scoped to the account bound
  to the authenticated device. Device ids, history and sync state are checked
  against that account.

### Spotify OAuth and token vault
- Backend-only Authorization Code + PKCE (S256), with a high-entropy,
  single-use, expiring `state` stored hashed. The client secret never leaves
  the backend.
- One exact redirect URI: `${PUBLIC_URL}/v1/auth/spotify/callback`. Non-loopback
  `PUBLIC_URL` values must be HTTPS; the backend refuses to start otherwise
  when Spotify is configured.
- Mobile OAuth redirects only to the configured custom scheme
  (`MOBILE_REDIRECT_URI`, default `harmonia://auth/callback`). The exchange code
  is single-use, stored hashed, expires in 2 minutes and is bound to the
  device creation step.
- Spotify token bundles are sealed with XChaCha20-Poly1305 using a fresh
  192-bit (24-byte) nonce per write and a 256-bit master key from
  `HARMONIA_MASTER_KEY`. The key must decode to exactly 32 bytes.
- Spotify access tokens are refreshed server-side. A 401 from Spotify triggers
  one refresh and retry; clients never receive Spotify tokens.
- Long-lived device tokens and Spotify tokens are never logged, echoed in
  errors, put in URLs, or stored in the repository. Short-lived secrets that
  must travel in a URI by design (the one-time pairing secret in the QR
  payload, the sign-in `user_code` in `/device?code=`, OAuth `state`/`code`
  and the two-minute mobile exchange code) are short-lived and single-use.

### QR pairing
- Desktop `POST /v1/pairing/sessions` creates a 256-bit pairing secret, returns
  the `harmonia://pair?...` payload and QR SVG, and stores only the SHA-256
  hash. TTL is 120 seconds.
- `POST /v1/pairing/claim` consumes the secret atomically
  (`UPDATE … WHERE claimed_at IS NULL` with expiry/cancel checks), so it works
  once even under concurrent requests. Reuse returns `pairing_used`; expiry
  returns `pairing_expired`. Claims are rate-limited per IP.
- The QR carries no long-lived token, no Spotify token and no password. On a
  successful claim the backend issues a new device token pair on the desktop's
  account and notifies the desktop over its authenticated WebSocket.
- Cancelling a session marks it cancelled; it cannot be claimed afterwards.

### Backend API and WebSocket
- Request bodies are capped at 128 KiB; WebSocket frames at 128 KiB. Framework
  rejections are normalized to JSON errors.
- Security headers on every response: CSP, `X-Content-Type-Options`,
  `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, HSTS,
  `Permissions-Policy`, `Cache-Control: no-store`.
- No CORS headers: cross-origin browser scripts cannot read API responses.
  State-changing JSON endpoints still require a bearer token and are not
  reachable through simple cross-origin form posts.
- Per-IP rate limits on sign-in, pairing, refresh and other sensitive routes.
  `X-Forwarded-For` is honored only when `TRUST_PROXY=true`, and the right-most
  proxy-appended address is used so clients cannot spoof their bucket.
- Routes not listed in `docs/API.md` return a JSON 404. HTML pages escape all
  dynamic values and use a strict CSP without inline scripts.
- WebSocket upgrade requires a valid bearer token in the `Authorization`
  header before upgrading. The server ignores client-supplied owner ids:
  `owner_device_id`, `owner_device_name`, timestamps and revisions are stamped
  from the authenticated connection.
- Remote commands are validated, routed only to a live connection of the same
  account (explicit target or current playback owner), tracked by
  `command_id`, answered with `command_ack`, and time out after 15 seconds.
  Offline targets receive `target_offline`; clients cannot forge results for
  another account.
- Message flood limits (120 text or binary messages / 10 s) send an error and
  close abusive WebSocket connections with policy violation `1008`.

### Windows desktop
- Harmonia device session and Soloist API key are stored in Windows Credential
  Manager through the OS credential API, under service `harmonia-desktop`.
  `settings.json` holds no secrets.
- Tauri exposes only a narrow command surface. JavaScript has no shell, file
  system, or HTTP capability; external links pass through a Rust allowlist
  (HTTPS, or HTTP only for loopback) before opening the system browser.
- WebView CSP restricts scripts to the bundled app, styles/fonts/images to
  local/self/HTTPS images, and connections to Tauri IPC.
- Lyrics lookup (`lyrics_get`) runs in the Rust host against
  `https://lrclib.net/api` only, because CSP blocks webview fetch. It sends the
  track title, artist, album and duration, never tokens, account or device
  ids; inputs are checked for length and control characters, and requests
  time out after 8 s.
- The Windows media session exposes the now-playing title, artist, album,
  timeline and a validated HTTPS cover URL to local media-session readers.
  Windows fetches the cover image from that URL when a reader asks for it; no
  tokens, file paths or device ids are published, and non-HTTPS or overlong
  cover URLs are ignored.
- Window controls are limited to the custom title bar: dragging, minimise,
  toggle maximise and close permissions for the `main` window only; close
  still goes through the hide-to-tray handler.
- Soloist is started with `--ws 127.0.0.1:0`; its port is read from the
  private data directory after launch. The local API is never exposed on a
  LAN interface.
- Backend URLs must be HTTPS, or HTTP only on loopback. Redirecting to an
  untrusted scheme is rejected.
- WASAPI process-loopback audio is processed in memory only. Nothing is
  recorded, written to disk, or transmitted.

### iPhone
- Device tokens live in the Keychain
  (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), not in
  `UserDefaults`. The backend URL is not a secret. Sign-out clears local tokens
  immediately and an epoch check stops an in-flight token refresh from saving
  tokens after sign-out.
- App Transport Security allows HTTPS and local networking only
  (`NSAllowsLocalNetworking`); arbitrary HTTP loads are off.
- Camera access is used only for QR scanning, with a clear usage string.
- Local audio files are copied into the app's Documents sandbox through the
  system file importer. The app can read only files the user selects.
- No paid entitlements, push, iCloud, associated domains, App Groups or
  extensions. Free-account sideloading works (7-day signature expiry).

## Known limits and accepted risks

- **Self-hosted server trust.** The backend can read Spotify tokens while
  sealed because it needs them to call Spotify. Protect the VM, `.env` and
  backups. Use TLS (`PUBLIC_URL=https://…`) outside loopback.
- **Soloist CLI key.** Soloist accepts its API key only as `-k KEY` on the
  command line (no config file or environment variable). Another process
  running as the same Windows user can inspect process arguments. Do not run
  untrusted software as your Windows user. Harmonia never logs the key.
- **Local Soloist socket.** Soloist's WebSocket has no authentication by
  design. Binding it to loopback limits access to local processes. Do not
  change it to a LAN address.
- **WASAPI process loopback** captures only Soloist's process tree into RAM
  for visualisation, so other apps' audio does not move the visuals. Process
  loopback requires Windows 11 (build 20348 or newer); on older builds capture
  fails and visuals pause rather than falling back to the whole output mix.
- **Spotify Development Mode** is personal, non-commercial use with Premium
  and up to five allowlisted users. Do not expose a single Spotify app's
  tokens to untrusted users.
- **Sideloaded IPA** is unsigned until SideStore/AltStore/Sideloadly re-sign it
  with your own Apple ID. Free Apple IDs expire after 7 days. Only install
  builds you compiled from this repository.
- **Loss of the master key or `.env`** makes encrypted Spotify tokens
  unrecoverable. Keep a backup in a password manager.
- No third-party security audit has been performed. Treat this as a personal
  project and review before exposing it to the public internet for others.

## Reporting a vulnerability

Open a private GitHub security advisory on
`https://github.com/evictedclient/harmonia-music/security/advisories/new`.
Do not include real tokens, `.env` contents, pairing links or personal data
in public issues. Include the affected version, a short description and
reproduction steps with placeholder secrets.

## Secret hygiene checklist

- `.env`, cookies, tokens, keys and provisioning files are ignored by
  `.gitignore`; only `.env.example` with placeholders is committed.
- Never paste real keys into issues, pull requests, chat, screenshots or
  Obsidian notes.
- Rotate `SPOTIFY_CLIENT_SECRET` and regenerate `HARMONIA_MASTER_KEY` if they
  may have leaked, then sign in with Spotify again on each device.
- Regenerate the Soloist API key in the Spotify developer dashboard if it was
  exposed; replace it in Settings → Soloist.
- Unlink lost phones in Devices. Unlinking revokes tokens and live sockets.
