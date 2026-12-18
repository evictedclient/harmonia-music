# Harmonia — deployment

The backend is a single Rust binary with SQLite storage. A free Oracle Cloud
VM runs it behind Caddy (automatic HTTPS) with Docker Compose. The complete
step-by-step OCI guide, written for a Windows PC and the OCI web console,
lives in [`deploy/oracle-cloud/README.md`](../deploy/oracle-cloud/README.md).
This page is the short map and covers the automated image pipeline.

## What gets deployed

```
Internet ──HTTPS/WSS──▶ Caddy (ports 80/443, automatic TLS)
                             │ private Docker network
                             ▼
                       harmonia-backend:8787
                             │ /data/harmonia.db (named volume)
```

- `Dockerfile` — multi-stage build (`rust:1.95-bookworm` builder,
  `debian:bookworm-slim` runtime), non-root UID 10001, `/data` volume,
  health check. Works on x86_64 and arm64.
- `deploy/docker-compose.yml` — `backend` + `caddy`, resource limits (384 MB
  and 128 MB), non-root/no-new-privileges, log rotation. Only Caddy publishes
  ports; 8787 is never exposed publicly.
- `deploy/Caddyfile` — automatic Let's Encrypt TLS, HSTS and security headers,
  access logging discarded so OAuth callback query strings and pairing links
  never reach access logs.
- `.env.example` — every setting with placeholders and comments. Copy to
  `.env` on the server; never commit `.env`.

## Container image pipeline

`.github/workflows/backend-image.yml` runs on pushes to `main` that touch the
backend, Spotify client, protocol, lockfile or Dockerfile, on version tags,
and on manual dispatch. It builds a multi-architecture image with Buildx and
pushes to:

```
ghcr.io/evictedclient/harmonia-music-backend:latest      # main branch
ghcr.io/evictedclient/harmonia-music-backend:0.1.0       # tag v0.1.0
ghcr.io/evictedclient/harmonia-music-backend:0.1
```

The Oracle guide pulls this image on the VM. If the package is private, log in
on the VM with a GitHub token that can read packages
(`docker login ghcr.io -u <github-user>`). Making the package public lets the
VM pull it without credentials.

You can also build locally on Windows with Docker Desktop:

```powershell
docker build -t harmonia-backend:local .
cd deploy
docker compose --env-file ../.env up -d --build
```

The same `.env` requirements apply: `PUBLIC_URL` must match how clients reach
the backend and the Spotify redirect URI.

## Required environment

| Variable | Example | Notes |
| --- | --- | --- |
| `PUBLIC_URL` | `https://harmonia.example.com` | HTTPS for any non-loopback host. Exact base URL used in OAuth redirect and QR links. |
| `SPOTIFY_CLIENT_ID` | from dashboard | Your own personal Spotify app. |
| `SPOTIFY_CLIENT_SECRET` | from dashboard | Never commit; backend only. |
| `HARMONIA_MASTER_KEY` | `openssl rand -base64 32` | 32 bytes, base64. Encrypts Spotify tokens. Back it up in a password manager. |
| `HARMONIA_DOMAIN` | `harmonia.example.com` | Caddy hostname; must match `PUBLIC_URL` host. |
| `ACME_EMAIL` | `you@example.com` | Let's Encrypt expiry notices. |
| `HARMONIA_IMAGE_TAG` | `latest` or `v0.1.0` | Pin a release tag in production. |
| `MOBILE_REDIRECT_URI` | `harmonia://auth/callback` | Must stay in sync with the iOS app URL scheme. |
| `TRUST_PROXY` | `true` in Compose | Honor the right-most `X-Forwarded-For` hop from Caddy. Keep `false` for direct connections. |

The Compose stack forces `BIND_ADDR=0.0.0.0:8787`,
`DATABASE_URL=sqlite:///data/harmonia.db` and `TRUST_PROXY=true`.

## Oracle Cloud in ten minutes (summary)

Full details, commands and troubleshooting: [`deploy/oracle-cloud/README.md`](../deploy/oracle-cloud/README.md).

1. Create an Always Free VM (Ubuntu 24.04, `VM.Standard.E2.1.Micro` or
   Ampere A1) with a reserved public IP.
2. Point a DNS A record (for example `harmonia.example.com`) at that IP.
3. OCI Security List ingress: TCP 22 from your IP, TCP 80/443 and UDP 443
   from anywhere. Never open 8787. On Ubuntu, add matching iptables ACCEPT
   rules before the default REJECT and persist them.
4. Install Docker Engine + Compose plugin using Docker's Ubuntu repository.
5. Clone the repository, copy `.env.example` to `.env`, `chmod 600 .env`, and
   fill in the values.
6. `cd deploy && docker compose --env-file ../.env pull backend && docker compose --env-file ../.env up -d`.
7. Verify `https://<domain>/healthz` and `/v1/meta`; Caddy obtains TLS
   automatically.
8. In the desktop app enter `https://<domain>`, sign in with Spotify, then
   scan the pairing QR from the phone.
9. Schedule backups of the `harmonia_harmonia-data` volume (step 8 of the OCI
   guide) and keep `.env` separately in a password manager.

## Shared host with existing Caddy

If the VM already runs a host Caddy on ports 80/443 for other sites, do **not**
start the bundled `caddy` service from `deploy/docker-compose.yml`. Run only
the backend container, published on loopback, and add a site block to the
host Caddy. The repo includes `deploy/docker-compose.host-caddy.yml` for this.

1. Configure `~/harmonia/.env` (mode 600) with `PUBLIC_URL=https://<domain>`,
   `HARMONIA_DOMAIN=<domain>`, `HARMONIA_IMAGE_TAG=0.2.4`, the Spotify keys and
   a `HARMONIA_MASTER_KEY` from `openssl rand -base64 32`.
2. Add the site block to the host Caddyfile. Back up first, append once, then
   validate and reload:

   ```bash
   sudo cp -a /etc/caddy/Caddyfile /etc/caddy/Caddyfile.before-harmonia
   sudo tee -a /etc/caddy/Caddyfile >/dev/null <<'CADDY'

   harmonia.example.com {
      encode zstd gzip
      reverse_proxy 127.0.0.1:8788
   }
   CADDY
   caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
   sudo systemctl reload caddy
   ```
3. From `~/harmonia/deploy`, pull and start only the backend:

   ```bash
   docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml pull backend
   docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml up -d backend
   docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml ps
   curl -fsS https://harmonia.example.com/healthz
   curl -fsS https://harmonia.example.com/v1/meta
   ```

- Always include `-f docker-compose.host-caddy.yml` and name `backend` on a
  shared host. Plain `docker compose up -d` starts the bundled Caddy and will
  collide with ports 80/443.
- The backend is published only on `127.0.0.1:8788`; do not open 8788 in the
  OCI security list or host firewall. Data lives in the `harmonia_harmonia-data`
  volume, same as the dedicated-VM stack.
- Another project's installer may overwrite `/etc/caddy/Caddyfile`. If that
  happens, re-append the Harmonia block, validate, and reload Caddy.
- Back up the data volume and `.env` (for example under
  `~/harmonia-backups`, mode 700):

  ```bash
  cd ~/harmonia/deploy
  TS=$(date +%F-%H%M)
  COMPOSE="docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml"
  mkdir -p ~/harmonia-backups && chmod 700 ~/harmonia-backups
  $COMPOSE stop backend
  docker run --rm -v harmonia_harmonia-data:/data:ro \
    -v "$HOME/harmonia-backups:/backup" alpine sh -c \
    "tar czf /backup/harmonia-data-$TS.tgz -C /data . && chown $(id -u):$(id -g) /backup/harmonia-data-$TS.tgz"
  $COMPOSE start backend
  cp -p ~/harmonia/.env "$HOME/harmonia-backups/harmonia-env-$TS.bak"
  chmod 600 ~/harmonia-backups/*.bak
  ```

  Copy the backups off the VM. The `.bak` file contains the master key and,
  once Spotify is configured, the Spotify secret: keep it in a password
  manager, never in the repository or vault.

## Spotify dashboard alignment

Register exactly:

```
https://<domain>/v1/auth/spotify/callback
```

For local testing only, you may also register
`http://127.0.0.1:8787/v1/auth/spotify/callback`. `localhost` is not accepted
by Spotify; explicit loopback IPs or HTTPS are required. Add testers under
User Management (up to five users in Development Mode).

## Upgrades and rollback

Dedicated VM where the bundled Caddy owns ports 80/443:

```bash
cd ~/harmonia
git pull
cd deploy
docker compose --env-file ../.env pull backend
docker compose --env-file ../.env up -d
docker compose --env-file ../.env ps
docker compose --env-file ../.env logs --tail=100 backend
```

Shared host with an existing Caddy: use the override and start only `backend`
(see "Shared host with existing Caddy" above).

```bash
cd ~/harmonia
git checkout main
git pull --ff-only
cd deploy
docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml pull backend
docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml up -d backend
docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml ps
docker compose --env-file ../.env -f docker-compose.yml -f docker-compose.host-caddy.yml logs --tail=100 backend
```

Migrations run at startup and are additive. Pin `HARMONIA_IMAGE_TAG` to roll
back an image, and restore the latest SQLite backup if a schema change
requires it. Back up `.env` (especially `HARMONIA_MASTER_KEY`) separately;
losing it means stored Spotify tokens cannot be decrypted.

## Client releases and auto-updates

Normal GitHub releases (not prerelease) carry the signed Windows installer,
its `.sig`, `latest.json` and the unsigned iOS IPA. The desktop updater reads
`https://github.com/evictedclient/harmonia-music/releases/latest/download/latest.json`;
if a newer release is published as prerelease, existing apps will not see it.
The signing key is stored only in the `TAURI_SIGNING_PRIVATE_KEY` Actions
secret and in the owner's password manager; see `docs/SETUP.md` "Releasing an
update". Bump the workspace/desktop/iOS versions before tagging `vX.Y.Z`;
both release workflows reject a mismatched tag. The iOS app checks releases
but sideloaded apps must be reinstalled manually with a sideload tool.

## Operational checklist

- [ ] DNS A/AAAA record points to the VM.
- [ ] Only 22, 80, 443 reachable; backend port not published.
- [ ] `PUBLIC_URL` uses `https://`, matches Caddy and Spotify redirect URI.
- [ ] `.env` has mode 600; master key stored in a password manager.
- [ ] `https://<domain>/healthz` returns 200 with security headers.
- [ ] `https://<domain>/v1/meta` shows `spotify_configured: true`.
- [ ] Desktop sign-in works; pairing QR links work from the phone.
- [ ] Backup of `/data` copied off the VM.
- [ ] Unattended upgrades and NTP enabled.

## What was verified

The backend's 31 tests (16 unit + 15 integration) pass, the release binary
builds, and it boots and answers `/healthz` and `/v1/meta` with security
headers. The multi-architecture container image is built in GitHub Actions
and published to GHCR.

The two-container Compose/Caddy stack was not run on the development PC (it
had no Docker daemon). A shared-host deployment (host Caddy plus a loopback
backend container using `deploy/docker-compose.host-caddy.yml`) was verified
live on Oracle Cloud on 2026-12-17: Let's Encrypt TLS, HTTP→HTTPS redirect,
`/healthz`, `/v1/meta` (`spotify_configured: true` after adding the Spotify
credentials with `~/set-harmonia-spotify.sh`), `/device`, security headers, and
isolation of the backend port from the internet. The owner confirmed live
sign-in and device pairing work. The deployed backend was upgraded to v0.2.4
on 2026-12-18 from `main` commit `9304a93` using the shared-host override;
`/healthz` and `/v1/meta` report `version: "0.2.4"`, `spotify_configured:
true`, existing host sites stayed up and the container is healthy. Earlier
upgrades went through v0.2.0 (2026-12-17, `c9a274a`), v0.2.1, v0.2.2
(`c666b63`) and v0.2.3 (`eb78fef`); mode-600 `.env` backups are in
`~/harmonia-backups` (`harmonia-env-20261218-pre-0.2.4.bak` is the latest).
The backend image
workflow publishes tags `X.Y.Z`, `X.Y`, `latest` and `main`; it serializes
runs and builds `linux/amd64` and `linux/arm64` on native runners to avoid
QEMU timeouts and shared-cache races.
