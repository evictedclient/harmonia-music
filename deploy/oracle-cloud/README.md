# Deploying the Harmonia backend on Oracle Cloud

This guide takes you from a Windows PC to a working HTTPS backend on an
Oracle Cloud **Always Free** VM. The backend is one small Rust binary plus
SQLite; Caddy handles TLS. No Oracle CLI is required — everything can be done
in the OCI web console, PowerShell, and a browser.

Expected cost: **0** on the Always Free tier. A `VM.Standard.E2.1.Micro`
(1 OCPU, 1 GB RAM, x86_64) or an Ampere A1 instance (arm64) is enough.

---

## 1. What you need

- An Oracle Cloud account.
- A domain or hostname that points to the VM, for example
  `harmonia.example.com` (any registrar). A free dynamic-DNS hostname such as
  DuckDNS also works; Caddy only needs a public DNS name for Let's Encrypt.
- A Spotify Developer app (Development Mode / Personal tier):
  1. Open <https://developer.spotify.com/dashboard> and create an app.
  2. Add the redirect URI exactly:
     `https://<your-domain>/v1/auth/spotify/callback`
     (HTTPS, no trailing slash, no `localhost`).
  3. Copy the **Client ID** and **Client Secret**.
  4. Under **User Management**, add the Spotify accounts that may use the app
     (up to five). The app owner needs Spotify Premium.
- The Harmonia repository (GitHub) so you can copy `deploy/` and `.env.example`
  to the server.

> Developer Mode rules (2026): the app owner needs Premium, up to five users
> can be allowlisted, and some Spotify sections (Browse, recommendations,
> artist top tracks, batch endpoints, non-owned playlist items) are not
> available. Harmonia handles those limits and labels missing sections.

---

## 2. Create the VM

1. In the OCI console: **Compute → Instances → Create instance**.
2. Name it `harmonia-backend`. Choose an Always Free eligible shape:
   - `VM.Standard.E2.1.Micro` (AMD, x86_64) — simplest; or
   - an Ampere A1 shape (arm64) if your tenancy offers it.
3. Image: **Ubuntu 24.04** (or 22.04).
4. Under **Networking**, create or select a VCN with a public subnet and
   assign a public IPv4 address. If you want the address to survive reboots,
   reserve it: **Networking → IP management → Reserved public IPs**.
5. Add your SSH public key (or let OCI generate a key pair and download the
   private key).
6. Create the instance and note its public IP.

Add a DNS **A record** for `harmonia.example.com` pointing at that IP. Verify
from Windows:

```powershell
Resolve-DnsName harmonia.example.com
```

---

## 3. Open only ports 22, 80, 443

### OCI Security List (or Network Security Group)

In the VCN's public subnet security list, add **Ingress** rules:

| Source | Protocol | Destination port | Purpose |
| --- | --- | --- | --- |
| Your home IP `/32` (if it changes, update it) | TCP | 22 | SSH |
| `0.0.0.0/0` | TCP | 80 | Let's Encrypt HTTP challenge + HTTP→HTTPS |
| `0.0.0.0/0` | TCP | 443 | HTTPS/WSS |
| `0.0.0.0/0` | UDP | 443 | HTTP/3 (optional) |

Do **not** open 8787. The backend listens only on the private Docker network.

### Ubuntu host firewall

Oracle's Ubuntu images ship with iptables rules that reject most traffic even
after you edit the security list. Connect and allow the ports before the
REJECT rule:

```bash
ssh -i C:\path\to\key.pem ubuntu@<PUBLIC_IP>

sudo iptables -L INPUT -n --line-numbers        # inspect existing rules
sudo iptables -I INPUT 1 -p tcp --dport 80 -j ACCEPT
sudo iptables -I INPUT 1 -p tcp --dport 443 -j ACCEPT
sudo iptables -I INPUT 1 -p udp --dport 443 -j ACCEPT
sudo apt-get update
sudo apt-get install -y iptables-persistent
sudo netfilter-persistent save
sudo iptables -L INPUT -n --line-numbers        # confirm ACCEPT rules are before REJECT
```

Keep the existing SSH rule limited to your address if possible. Never put
`8787` in the host firewall or OCI security list.

---

## 4. Install Docker on the VM

```bash
# Docker's official apt repository (Ubuntu)
sudo apt-get update
sudo apt-get install -y ca-certificates curl gnupg
sudo install -m 0755 -d /etc/apt/keyrings
curl -fsSL https://download.docker.com/linux/ubuntu/gpg | sudo gpg --dearmor -o /etc/apt/keyrings/docker.gpg
sudo chmod a+r /etc/apt/keyrings/docker.gpg
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.gpg] https://download.docker.com/linux/ubuntu $(. /etc/os-release && echo $VERSION_CODENAME) stable" | sudo tee /etc/apt/sources.list.d/docker.list > /dev/null
sudo apt-get update
sudo apt-get install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
sudo systemctl enable --now docker
sudo usermod -aG docker $USER
```

Log out and back in (or run `newgrp docker`) so `docker` works without sudo.
Check: `docker compose version`.

If you plan to build the image on the VM (instead of pulling from GHCR), add
swap first on a 1 GB machine:

```bash
sudo fallocate -l 2G /swapfile && sudo chmod 600 /swapfile
sudo mkswap /swapfile && sudo swapon /swapfile
echo '/swapfile none swap sw 0 0' | sudo tee -a /etc/fstab
```

---

## 5. Fetch Harmonia and configure secrets

From your Windows PC, either clone the repository on the VM or copy the
needed files with `scp`. The simplest path is cloning on the VM:

```bash
sudo apt-get install -y git
git clone https://github.com/evictedclient/harmonia-music.git harmonia
cd harmonia
# optional: git checkout v0.1.0   (pin a release)
cp .env.example .env
chmod 600 .env
nano .env
```

Fill in `.env`:

```dotenv
PUBLIC_URL=https://harmonia.example.com
SPOTIFY_CLIENT_ID=...your Spotify client id...
SPOTIFY_CLIENT_SECRET=...your Spotify client secret...
HARMONIA_MASTER_KEY=<output of: openssl rand -base64 32>
HARMONIA_DOMAIN=harmonia.example.com
ACME_EMAIL=you@example.com
HARMONIA_IMAGE_TAG=latest
```

Rules:

- `PUBLIC_URL` has no trailing slash and must match the host in
  `HARMONIA_DOMAIN` and the redirect URI registered at Spotify.
- Generate `HARMONIA_MASTER_KEY` with `openssl rand -base64 32` on the VM.
  Store a copy in your password manager. Without it, encrypted Spotify tokens
  cannot be decrypted and every user must sign in with Spotify again.
- `.env` is in `.gitignore`; never commit it, paste it into chats, or include
  it in backups you share.
- Do not set `DATABASE_URL` to a path outside `/data`; the Compose stack sets
  `sqlite:///data/harmonia.db` and stores the database in the
  `harmonia_harmonia-data` volume.

---

## 6. Start the stack

The GitHub workflow `.github/workflows/backend-image.yml` publishes a
multi-architecture image to:

```
ghcr.io/evictedclient/harmonia-music-backend:<tag>
```

On the VM:

```bash
cd ~/harmonia/deploy

# Option A (recommended): pull the prebuilt image.
# If the GHCR package is private, log in first with a GitHub token that has
# read:packages:  docker login ghcr.io -u <github-user>
docker compose --env-file ../.env pull backend
docker compose --env-file ../.env up -d

# Option B: build on the VM (slower; needs the 2 GB swap above).
# docker compose --env-file ../.env up -d --build
```

If the VM already runs a host Caddy on ports 80/443 for other sites, do not
start this stack's `caddy` service. Use `deploy/docker-compose.host-caddy.yml`
to run only the backend on loopback and add a host Caddy site block; see
"Shared host with existing Caddy" in [`docs/DEPLOYMENT.md`](../../docs/DEPLOYMENT.md).

Check status and logs:

```bash
docker compose --env-file ../.env ps
docker compose --env-file ../.env logs -f backend
curl -sS https://harmonia.example.com/healthz
curl -sS https://harmonia.example.com/v1/meta
```

`/v1/meta` should report `"protocol_version": 1` and
`"spotify_configured": true`. Open `https://harmonia.example.com/device` in a
browser to see the Harmonia sign-in page (it will say the link has no code,
which is expected).

The database migrations run automatically on first start. Caddy obtains and
renews TLS certificates automatically; its volumes keep the certificates
across container restarts.

---

## 7. Connect the apps

1. **Windows desktop:** open Settings, set the backend URL to
   `https://harmonia.example.com`, then **Sign in**. Harmonia opens
   `https://harmonia.example.com/device?code=…` in your browser; press
   **Continue with Spotify**.
2. **iPhone:** in Harmonia tap **Scan desktop QR** and scan the code shown in
   the desktop's Devices panel. The phone receives its own device token on
   the same account (the QR is single-use and expires after two minutes).
3. **Soloist (desktop playback):** install your own Spotify Soloist build on
   the PC, create your Soloist API key in the Spotify dashboard, and enter the
   executable path and key in Harmonia's Settings. Soloist is separate from
   backend authentication.

---

## 8. Backups and restore

All persistent state is in two Docker volumes: `harmonia_harmonia-data`
(SQLite database) and `harmonia_caddy-data` (TLS certificates; re-issuable).

Online-safe backup of the SQLite volume (briefly pauses the backend so the
file is consistent):

```bash
cd ~/harmonia/deploy
mkdir -p ~/harmonia-backups
chmod 700 ~/harmonia-backups
docker compose --env-file ../.env stop backend
docker run --rm \
  -v harmonia_harmonia-data:/data:ro \
  -v "$HOME/harmonia-backups:/backup" \
  alpine sh -c 'tar czf /backup/harmonia-data-$(date +%F-%H%M).tgz -C /data .'
docker compose --env-file ../.env start backend
```

Copy backups off the VM (from Windows PowerShell):

```powershell
scp -i C:\path\to\key.pem ubuntu@<PUBLIC_IP>:~/harmonia-backups/harmonia-data-*.tgz .
```

Restore:

```bash
cd ~/harmonia/deploy
docker compose --env-file ../.env stop backend
docker run --rm \
  -v harmonia_harmonia-data:/data \
  -v "$HOME/harmonia-backups:/backup:ro" \
  alpine sh -c 'rm -rf /data/* && tar xzf /backup/harmonia-data-YYYY-MM-DD-HHMM.tgz -C /data'
docker compose --env-file ../.env start backend
```

Back up `.env` separately in a password manager, never in the repository.
A cron entry on the VM can run the backup block daily; keep a few days of
tarballs.

What is in the database: Harmonia accounts, encrypted Spotify token bundles,
hashed device tokens, devices, pairing metadata, synced playback/settings and
history. Deleting the volume resets the server; Spotify tokens are also lost
if `HARMONIA_MASTER_KEY` changes.

---

## 9. Upgrades and rollback

```bash
cd ~/harmonia
git pull
cd deploy
docker compose --env-file ../.env pull backend
docker compose --env-file ../.env up -d
docker compose --env-file ../.env ps
docker compose --env-file ../.env logs --tail=100 backend
```

Migrations run at startup and are additive. For a controlled rollback, pin
`HARMONIA_IMAGE_TAG=v0.1.0` (or the previous tag) in `.env` and run
`docker compose --env-file ../.env up -d`; restore the database backup if a schema change ever
requires it.

---

## 10. Operations and hardening

- **Updates:** `sudo apt-get update && sudo apt-get upgrade -y`; enable
  `unattended-upgrades`.
- **SSH:** disable password login and restrict port 22 to your IP. Keep your
  private key safe.
- **Firewall:** only 22, 80, 443. The backend container has no published port.
- **Resource limits:** Compose caps the backend at 384 MB RAM and Caddy at
  128 MB; both are comfortable on a 1 GB VM. Watch with `docker stats`.
- **Logs:** `docker compose --env-file ../.env logs` shows backend logs; the backend never logs
  tokens, pairing secrets or QR SVGs. Caddy access logging is discarded so
  OAuth callback query strings never reach access logs.
- **Time:** keep NTP enabled (`timedatectl status`); position sync and token
  expiry use wall-clock time.
- **Optional systemd notes:** Docker's service is enabled at boot and both
  containers use `restart: unless-stopped`, so they come back after a reboot.
  If you run the binary without Docker, create a dedicated `harmonia` user,
  keep `/data` owned by it, load env vars from a root-only env file, and use:

  ```ini
  [Unit]
  Description=Harmonia backend
  After=network-online.target
  Wants=network-online.target

  [Service]
  User=harmonia
  EnvironmentFile=/etc/harmonia/backend.env
  ExecStart=/usr/local/bin/harmonia-backend
  Restart=on-failure
  NoNewPrivileges=true
  ProtectSystem=strict
  ReadWritePaths=/data

  [Install]
  WantedBy=multi-user.target
  ```

---

## 11. Troubleshooting

| Symptom | Check |
| --- | --- |
| `curl https://…/healthz` times out | OCI security list and host iptables for 80/443; DNS points to the public IP. |
| Caddy cannot get a certificate | Port 80 reachable from the internet; DNS A record correct; `docker compose --env-file ../.env logs caddy` (if you temporarily enable logging). |
| `502 Bad Gateway` | `docker compose --env-file ../.env ps`; backend unhealthy or still starting. `docker compose --env-file ../.env logs backend`. |
| Backend exits with configuration error | `.env` missing `HARMONIA_MASTER_KEY` or only one of `SPOTIFY_CLIENT_ID` / `SPOTIFY_CLIENT_SECRET` is set. |
| `invalid_client` or redirect error at Spotify | Redirect URI in the dashboard must be exactly `https://<domain>/v1/auth/spotify/callback`. |
| Sign-in works, catalogue sections missing | Normal Development Mode limits (non-owned playlist items, removed Browse/recommendation endpoints). See the app's unavailable labels. |
| Playback control returns premium error | The Spotify account needs Premium; the app owner needs Premium for Development Mode. |
| iPhone shows `429` after repeated pairing attempts | Pairing claim is limited to 30 attempts per 5 minutes per IP. Wait and try again. |
| Lost `HARMONIA_MASTER_KEY` | Generate a new key, update `.env`, restart. Stored Spotify tokens become unreadable; sign in with Spotify again to re-link. |

For architecture and the HTTP/WebSocket contract, see
[`docs/ARCHITECTURE.md`](../../docs/ARCHITECTURE.md) and
[`docs/API.md`](../../docs/API.md) in the repository.
