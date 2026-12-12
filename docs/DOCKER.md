# CosmicFace — Docker and Coolify setup

CosmicFace only **stores and serves**; it never runs models. That's why the
container is lightweight: CPU hardly matters — what matters is the size of the
models folder and the network.

## Where does data live?

| Path | Contents | Recommendation |
|---|---|---|
| `/data/models` | Downloaded model and dataset files (blob store) | **Bind-mount the NAS** |
| `/data/cosmicface.db` | SQLite catalog (metadata, job history) | Named Docker volume — do not put it on the NAS |
| `/data/.config/cosmicface/cosmicface.toml` | Settings made from the panel, password hash | Same volume |

SQLite is deliberately kept separate because lock management over CIFS/SMB is
not reliable (the same principle applies to the install on the main machine).

The container starts as root, switches to `PUID`/`PGID` (`docker/entrypoint.sh`)
and fixes the ownership of the `/data` and `/data/models` top-level folders.
**No recursive `chown` inside `/data/models`** — on millions of files over SMB
it takes minutes/hours. So the NAS folder must either be owned by `PUID:PGID`
or carry group write permission (`0775`).

## Environment variables (Coolify → Environment Variables)

None are required; all can be left empty. The table below matches `.env.example`.

| Variable | Default | Description |
|---|---|---|
| `MODELS_DIR` | `./data` | Models folder on the host (compose bind mount). For NAS: `/mnt/nas/cosmicface` |
| `PUID` / `PGID` | `1000` / `1000` | uid/gid the container runs as. **Must match the owner of the NAS folder** (`id -u`, `id -g`) |
| `COSMICFACE_HOST_PORT` | `8080` | Host port; inside the container it is always 8080 |
| `COSMICFACE_ADMIN_USERNAME` | `admin` | Name of the admin created on first start |
| `COSMICFACE_ADMIN_PASSWORD` | empty | First admin password (≥8 chars). Used only while the user table is empty |
| `COSMICFACE_ADMIN_PASSWORD_HASH` | empty | Alternative: Argon2 PHC hash. When set, this is used instead of the plaintext password |
| `COSMICFACE_HF_TOKEN` | empty | Token for gated/private HF repos |
| `COSMICFACE_UPDATE_CHECK_HOURS` | `24` | Background update **check** (no downloads). `0` = off |
| `COSMICFACE_REQUIRE_TOKENS` | `off` | Token policy on client endpoints: `off`, `lan` (LAN tokenless, internet requires tokens), `all` |
| `COSMICFACE_TRUSTED_PROXIES` | empty | Trusted reverse proxy CIDRs (comma-separated); for the real client IP |
| `COSMICFACE_PUBLIC_URL` | empty | Public address of this instance (e.g. `https://cf.example.com`) |
| `RUST_LOG` | `info,…` | Log level |

`COSMICFACE_DATA_DIR`, `COSMICFACE_DB_PATH`, `COSMICFACE_HOST` and
`COSMICFACE_PORT` are fixed in the compose file; don't change them unless needed.

### Generating a password hash

If you don't want to pass a plaintext password:

```bash
printf '%s' 'a-long-password' | docker run --rm -i cosmicface:latest cosmicface hash-password
```

Paste the output into the `COSMICFACE_ADMIN_PASSWORD_HASH` field.

> Note: `COSMICFACE_ADMIN_PASSWORD` is used only while the **user table is
> empty**. After the admin is created, passwords are managed from the panel;
> changing the ENV does not affect existing users. If you forget the password:
> deleting the `COSMICFACE_ADMIN_USERNAME` user and restarting the container
> creates a new admin (all tokens are regenerated too).

## Users, roles and API tokens

- In the panel, the **admin** adds/removes users, resets passwords, assigns roles.
- Each user manages their own password and **API tokens** (Settings → my account).
- Tokens are sent as `Authorization: Bearer cf_…`; only the SHA-256 digest is
  stored server-side, and the full token is shown once, at creation.
- With `COSMICFACE_REQUIRE_TOKENS=lan` or `all`, `/api`, `/v2` and `resolve`
  require a token (401). huggingface_hub: `export HF_TOKEN=cf_…`;
  Ollama: `--insecure` + `Authorization` header.
- Roles: `user` → view, download, own tokens; `admin` → additionally
  delete/edit, settings, user management.

## NAS connection (SMB only)

The container **does not mount SMB by itself** (privileges and credential-file
complexity). The right way: mount the share on the **host** and bind the folder
into the container.

1. Mount SMB on the host (via fstab or manually):

   ```bash
   sudo mount -t cifs //<NAS_IP>/<SHARE_NAME> /mnt/nas \
     -o credentials=/etc/cosmicface-nas.cred,uid=1000,gid=1000,vers=3.0,iocharset=utf8
   ```

   `/etc/cosmicface-nas.cred` (chmod 600, root):

   ```
   username=<NAS_USER>
   password=<NAS_PASSWORD>
   domain=<WORKGROUP>
   ```

2. In Coolify, add a volume: host path `/mnt/nas/cosmicface`, container path
   `/data/models`.

3. `MODELS_DIR=/mnt/nas/cosmicface` (if you use compose), or the same bind mount.

The NAS is never connected with a protocol other than SMB; `network_mode: host`
in the container is not needed either.

## Local test

```bash
cp .env.example .env      # edit it
docker compose up -d --build
curl http://localhost:8080/health
```

Panel: <http://localhost:8080>

## Coolify installation

For the step-by-step NAS mount, domain, auto-deploy, catalog migration and
verification: [docs/DEPLOY-COOLIFY.md](DEPLOY-COOLIFY.md). Summary:

1. **New Resource → Docker Compose** (or `Dockerfile`) → connect the Git
   repository; since `docker-compose.yml` is at the root, Coolify finds it
   automatically. (If the repo isn't in git yet, you need `git init` + a remote
   repository first.)
2. Enter the variables above in the **Environment Variables** tab.
3. **Persistent Storage**:
   - `cosmicface_data` → `/data` (catalog + settings)
   - Host bind → `/data/models` (NAS folder)
4. Health check path: `/health` (already defined in the compose file).
5. Domain/TLS is handled by Coolify; the dashboard and APIs are served from the
   same port (8080).

### Where is the NAS on Coolify?

- If Coolify is **on the same machine**: if `/mnt/nas` is mounted on the host,
  the bind mount works.
- If Coolify runs **on the NAS itself (Container Station)**: SMB is not needed;
  bind the share directly as a host folder (e.g. `/share/CosmicFace/cosmicface`).
  In this case CosmicFace runs 24/7 on the NAS, and the dev machine can be off.

## Updating

```bash
docker compose pull   # or build
docker compose up -d
```

Since the catalog stays in the volume, downloaded models and settings are preserved.

## Image size and resources

- Image ~120 MB (Debian slim + static SQLite; no separate Rust runtime needed).
- Memory: ~20–40 MB idle; grows during downloads according to concurrency.
- Disk usage: models only. The catalog is a few MB.