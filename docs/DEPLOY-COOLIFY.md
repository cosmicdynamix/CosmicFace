# CosmicFace — Coolify installation (step by step)

Goal: a CosmicFace instance at `https://cf.example.com`, running behind
Coolify's (another server on the same LAN) Traefik + Let's Encrypt. The existing
~92 GB model store stays where it is on the NAS; it is not copied, moved, or
re-owned. Only the SQLite catalog is migrated.

> Prerequisites: admin access on the Coolify server, SMB access to the NAS, and
> the `cosmicdynamix/CosmicFace` repository on GitHub (public, MIT).

---

## 0. Migration order (summary)

1. Drain the download queue on the old instance (see "Cutover sequence" below).
2. Stop the old instance.
3. Move the catalog + configuration into the Coolify volume
   (`scripts/migrate-catalog.sh`).
4. Create the Coolify resource, attach the domain, deploy.
5. Verify (health, login, `HF_ENDPOINT` download).

Details below; do not break the order.

---

## 1. Give the container access to the NAS

There are two ways. Pick one.

**Option A — Docker mounts the share (no host setup).** Use
`docker-compose.smb.yml`: Docker mounts the SMB share as a CIFS volume, the
same way CasaOS "network storage" works for Immich or Jellyfin. Nothing goes
into the host's fstab.

1. Coolify resource → **Docker Compose Location**: `/docker-compose.smb.yml`.
2. Environment variables:

   | Variable | Example |
   |---|---|
   | `NAS_HOST` | `192.168.1.100` (an IP is safest) |
   | `NAS_SHARE` | `CosmicFace` |
   | `NAS_PATH` | `/cosmicface` (folder inside the share; empty = share root) |
   | `NAS_USERNAME` | your NAS user |
   | `NAS_PASSWORD` | your NAS password (must not contain `,`) |

3. Deploy, then skip to section 2. In the dashboard keep Storage → Backend on
   **Local folder** (`/data/models`); the in-app "NAS share (SMB)" option is
   for desktop installs and does not apply inside a container.

Docker saves volume options when the volume is first created. If you change a
`NAS_*` variable later, remove the old `…cosmicface_models` volume once
(`docker volume rm`) and redeploy.

**Option B — mount the share on the host (section 1.1–1.2 below)** and point
`MODELS_DIR` in `docker-compose.yml` at it. As root on the Coolify server:

### 1.1 Credentials file (0600)

```bash
sudo tee /etc/cosmicface-nas.cred >/dev/null <<'EOF'
username=<NAS_USER>
password=<NAS_PASSWORD>
domain=<WORKGROUP>
EOF
sudo chmod 600 /etc/cosmicface-nas.cred
sudo chown root:root /etc/cosmicface-nas.cred
```

> `<NAS_USER>`/`<NAS_PASSWORD>`: the account that accesses the NAS share. Do not
> write the real values here; this document is only a template.

### 1.2 Persistent mount via fstab

```bash
sudo mkdir -p /mnt/nas
```

At the end of `/etc/fstab` (single line):

```
//<NAS_IP>/<SHARE_NAME> /mnt/nas cifs credentials=/etc/cosmicface-nas.cred,uid=<PUID>,gid=<PGID>,vers=3.0,iocharset=utf8,_netdev,nofail,x-systemd.automount 0 0
```

- `<NAS_IP>`: the NAS's LAN address (e.g. `10.0.0.5` — adapt to your real network).
- `<SHARE_NAME>`: the share name (e.g. `CosmicFace`).
- `uid`/`gid`: the uid/gid CosmicFace will run as — must be the **same** as
  `PUID`/`PGID` in compose (the Coolify container runs as `PUID:PGID`; it must be
  able to write to the NAS folder). Find them with `id -u` / `id -g`.
- `_netdev,nofail,x-systemd.automount`: so boot doesn't hang when the network is absent.

Activate and verify:

```bash
sudo systemctl daemon-reload
sudo mount -a
df -h /mnt/nas            # the share should appear
sudo mkdir -p /mnt/nas/cosmicface   # root of the model store
ls /mnt/nas/cosmicface    # the ~92 GB of models should be here
```

> Do **NOT** run `chown -R` on the existing model files. Only the top-level
> folder's owner should be `PUID:PGID`, or group write (`0775`) must be enough.
> The entrypoint only handles the `/data` and `/data/models` top-level folders.

---

## 2. Prepare the GitHub repository

The repo is `cosmicdynamix/CosmicFace` (public, MIT). Coolify will connect to it;
Coolify finds and uses `docker-compose.yml` at the root.

Before the first push: `README.md`, `LICENSE`, `SECURITY.md`, `.gitignore` must
be in the repository (`.env`, `*.db`, `docs/STATUS-*.md` are excluded via
`.gitignore`).

---

## 3. Create the Coolify resource

1. Coolify → **Projects** → new/existing project → **New Resource** → **Public
   Repository** (or Docker Compose). Repo: `cosmicdynamix/CosmicFace`, branch:
   `main`.
2. The build type should be detected as **Docker Compose** automatically (there
   is a `docker-compose.yml` at the root). If not, delete the resource and re-add
   it with the **Docker Compose** type.
3. Add them in the **Environment Variables** tab (Coolify → Environment):

   | Variable | Value |
   |---|---|
   | `MODELS_DIR` | `/mnt/nas/cosmicface` |
   | `PUID` / `PGID` | Same uid/gid as the NAS ownership (e.g. `1000` / `1000`) |
   | `COSMICFACE_ADMIN_PASSWORD` | Strong first password (≥8 chars) |
   | `COSMICFACE_REQUIRE_TOKENS` | `lan` |
   | `COSMICFACE_TRUSTED_PROXIES` | `10.0.0.0/8,172.16.0.0/12` |
   | `COSMICFACE_PUBLIC_URL` | `https://cf.example.com` |
   | `COSMICFACE_HF_TOKEN` | (only if you will download gated repos) |

   `COSMICFACE_DATA_DIR`, `COSMICFACE_DB_PATH`, `COSMICFACE_HOST`,
   `COSMICFACE_PORT` are fixed in compose; do not add them.

### 3.1 Domain and TLS

- Resource → **Domains** → **Add Domain**: `https://cf.example.com`, port
  `8080` (the in-container port). Coolify adds the Traefik configuration
  (labels) to the service itself; you don't need to write labels into
  `docker-compose.yml`.
- DNS: the A record for `cf.example.com` must point to the Coolify server's
  **public** IP (Cloudflare proxy off or "DNS only" — needed for Traefik's
  Let's Encrypt HTTP-01 validation).
- Let's Encrypt is automatic; certificate renewal is handled by Coolify/Traefik.

> Variables like `SERVICE_FQDN_COSMICFACE_8080` are Coolify's **internal**
> convention; do not write them into compose by hand. The right way is to define
> the domain in the UI above.

### 3.2 Auto-deploy (push → deploy)

Two paths for a public repository:

- **GitHub App (recommended):** Coolify → **Source Repositories / Apps** →
  install the GitHub App on Coolify once; select the repo
  `cosmicdynamix/CosmicFace`. Push events arrive via the App instead of webhooks,
  and Coolify deploys automatically.
- **Webhook:** GitHub repo → Settings → Webhooks →
  `https://<coolify>/hooks/<uuid>` (copy the webhook URL from the Coolify
  resource). Pushes to the `main` branch trigger it.

On deploy, Coolify runs `git pull` + compose build. For source-only commits the
build takes ~1-2 min because the dependency layer comes from cache (cargo-chef).

---

## 4. First deploy and catalog migration

### 4.1 Start empty first, then move the catalog (recommended)

On the first deploy the volume is empty; the panel asks for an admin on first
start (it is created automatically if you set `COSMICFACE_ADMIN_PASSWORD`). Since
the model files are already in place under `/data/models`, the catalog is rebuilt
within minutes via `reindex`:

```bash
docker exec -u root <container> chown 1000:1000 /data 2>/dev/null || true
docker exec <container> cosmicface reindex
```

`reindex` builds the catalog from the manifest/meta JSON files under
`/data/models`; it does not touch the files.

### 4.2 If you want to move the old catalog (download history is preserved)

On the dev machine (while the old instance is running):

```bash
scripts/migrate-catalog.sh \
    ~/.config/cosmicface/cosmicface.db \
    ./cosmicface-catalog-backup.db \
    ~/.config/cosmicface/cosmicface.toml
```

Output: `cosmicface-catalog-backup.db` + a `cosmicface.toml` copy next to it.
The source DB is **not touched** (online backup, `mode=ro`).

Then move it to the Coolify machine and put it into the volume:

```bash
# On the Coolify machine, while the container is running:
docker cp cosmicface-catalog-backup.db <container>:/data/cosmicface.db
docker exec <container> mkdir -p /data/.config/cosmicface
docker cp cosmicface.toml <container>:/data/.config/cosmicface/cosmicface.toml
docker exec -u root <container> chown 1000:1000 \
    /data/cosmicface.db /data/.config/cosmicface/cosmicface.toml
docker restart <container>
```

To find the volume's host path: `docker volume inspect <project>_cosmicface_data`.
(If `.db-wal`/`.db-shm` exist, move those too; the backup API folds the WAL into
the snapshot, so a single file is enough.)

> If the catalog is lost, it's no disaster: `cosmicface reindex` rebuilds it.

---

## 5. Cutover sequence (old instance → Coolify)

If zero-downtime matters:

1. **Drain the queue.** Wait until the jobs downloaded in the old panel finish
   (or clean up partial `_tmp` files with `docker exec <old> cosmicface cleanup-tmp`,
   then stop the jobs).
2. **Stop the old instance** — there must be a single writer: if the new instance
   writes to the same NAS folder while the old one is still running, they collide.
   ```bash
   # on the old machine
   pkill -f cosmicface   # or stop the systemd service
   ```
3. **Move the catalog** (4.2; also an alternative to 4.1).
4. **Coolify deploy** — the files on the NAS stay in place; only the catalog +
   config come over.
5. **Verify** (below).

---

## 6. Verification

```bash
# Health
curl -fsS https://cf.example.com/health

# Panel — log in from the browser (admin/password on first install, or the account from ENV)
https://cf.example.com/
```

Tokenless download from the LAN (with `COSMICFACE_REQUIRE_TOKENS=lan` the LAN is open):

```bash
HF_ENDPOINT=https://cf.example.com hf download <org>/<repo>
# or with the old name: huggingface-cli download ...
```

Download with a token from the internet:

```bash
export HF_TOKEN=cf_...   # the API token you generated in the panel
HF_ENDPOINT=https://cf.example.com hf download <org>/<repo>
```

Ollama-compatible registry:

```bash
OLLAMA_HOST=... # the /v2 endpoints for clients on the network
# example: ollama run cf.example.com/<model>:<tag>  (via the registry endpoints)
```

---

## 7. Hairpin-NAT warning (important)

`COSMICFACE_REQUIRE_TOKENS=lan` — "tokenless from the LAN, token from the
internet" — looks at the client IP. But if **from the LAN you also go to the
public domain** (via CF over router → WAN → back), the router sees you with the
public IP; behind Traefik the real LAN IP stays in `X-Forwarded-For`, and
CosmicFace only trusts and reads it from proxies listed in
`COSMICFACE_TRUSTED_PROXIES`.

Practical consequence: requests from the LAN to the public domain count as
"internet" and may require a token. Suggested solutions:

- **Split-DNS:** resolve `cf.example.com` to the Coolify server's LAN IP in
  LAN DNS → the request goes directly to the LAN, and the IP appears from the LAN
  CIDR.
- **LAN address:** access from the LAN via `http://<COOLIFY_LAN_IP>:8080` (if you
  publish the port in compose), or attach Traefik to a host on the LAN network.
- Or leave it as is: everyone uses a token — this is the most secure option.

---

## 8. Rollback

- **Code rollback:** Coolify → Deployments → the previous successful deploy →
  **Redeploy**. Since the catalog is in the volume, no data is lost.
- **Full rollback:** stop/delete the Coolify resource and restart the instance on
  the old machine (you moved the catalog in 4.2; to put it back, copy
  `cosmicface.db` from the volume back to the old machine's
  `~/.config/cosmicface/` path).
- **If the catalog is corrupt:** `docker exec <container> cosmicface reindex` (4.1).

### 8.1 Forgot the admin password

Run `cosmicface reset-password` in the Coolify container terminal (or from the
Coolify machine: `docker exec <container> cosmicface reset-password`). It
generates a random password, prints it once and stores its Argon2 digest. An
optional username argument resets another account (default: `admin`). Sign in
with the new password and change it under account settings; the user's existing
sessions are signed out, API tokens keep working. It is safe to run while the
server is up.

Note: changing `COSMICFACE_ADMIN_PASSWORD` does **not** reset an existing
account — that variable is only read when the catalog has no users yet.

---

## 9. Update flow

```bash
git add -A && git commit -m "..." && git push
```

The GitHub App/webhook triggers an automatic deploy on Coolify. The catalog and
models are preserved because they live in the volume/bind mount; only the image
is refreshed.