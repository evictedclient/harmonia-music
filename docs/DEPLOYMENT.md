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

```bash
cd ~/harmonia
git pull
cd deploy
docker compose --env-file ../.env pull backend
docker compose --env-file ../.env up -d
docker compose --env-file ../.env ps
docker compose --env-file ../.env logs --tail=100 backend
```

Migrations run at startup and are additive. Pin `HARMONIA_IMAGE_TAG` to roll
back an image, and restore the latest SQLite backup if a schema change
requires it. Back up `.env` (especially `HARMONIA_MASTER_KEY`) separately;
losing it means stored Spotify tokens cannot be decrypted.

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

## What was verified locally

The backend's 29 tests (16 unit + 13 integration) pass, the release binary
builds, and it boots and answers `/healthz` and `/v1/meta` with security
headers. The multi-architecture container image is built in GitHub Actions
and published to GHCR. This Windows machine had no Docker daemon and no Oracle
Cloud credentials, so a live Compose/Caddy run and an Oracle Cloud deployment
were not executed locally; use the steps above and `deploy/oracle-cloud/README.md`. rather than from this PC. Follow the OCI guide
and treat the first deployment as a check of your DNS, firewall and `.env`.
