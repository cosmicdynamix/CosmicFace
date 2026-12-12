# CosmicFace

**A self-hosted Hugging Face mirror for your own network.**

Download a model once from huggingface.co; every machine on your network then
pulls it from CosmicFace at LAN speed, through the same API the official
`huggingface_hub` client already uses. CosmicFace also serves models to Ollama
through its registry protocol.

CosmicFace stores and serves files. It **never runs models**, and it never
downloads anything on its own: a background check only tells you when a newer
upstream revision exists.

- One Rust binary, about 15 MB of RAM when idle
- Models on any folder or NAS share; the catalog in a small local SQLite file
- Web dashboard in English and Turkish, light and dark theme
- MIT licensed

## Features

**Hugging Face–compatible API.** Point `HF_ENDPOINT` at CosmicFace and
`hf download`, `huggingface_hub`, `transformers` and friends work unchanged.
Implemented endpoints:

| Endpoint | Purpose |
|---|---|
| `/{org}/{name}/resolve/{rev}/{path}` (also `/datasets/…`) | File download, with `Range` support |
| `/api/models/{org}/{name}` and `/revision/{rev}` | Repo info |
| `/api/models/{org}/{name}/tree/{rev}[/{path}]` | File listing |
| `/api/datasets/…` | The same for datasets |
| `/api/whoami-v2` | Token check |

**Ollama registry.** `/v2/{org}/{name}/manifests/{tag}` and `/v2/…/blobs/{digest}`
let `ollama pull` fetch GGUF models straight from the mirror.

**Download engine.** Parallel segmented downloads, resume after interruption,
size and SHA-256 verification before a file is accepted, a persistent queue that
survives restarts, and live progress in the dashboard. Files already in the store
are never downloaded twice ([docs/STORAGE-DEDUP.md](docs/STORAGE-DEDUP.md)).

**Dashboard.**
- **Catalog:** the three most recent downloads, models grouped by maker
  (Google, OpenAI, DeepSeek, Alibaba · Qwen, …), and a full list that can be
  sorted by date, name or maker.
- **Queue:** one card per model, with combined progress, speed and ETA, and
  bulk cancel/retry.
- **Settings:** storage, Hugging Face access, users, API tokens and
  maintenance.

**Access control.** The admin creates the users, and each user creates their
own API tokens. Client endpoints can be left open, protected only for internet
clients (`lan`), or protected everywhere (`all`).

## Quick start

```bash
git clone https://github.com/cosmicdynamix/CosmicFace.git
cd CosmicFace

export MODELS_DIR=/path/to/models              # where model files will live
export COSMICFACE_ADMIN_PASSWORD='a-long-password'

docker compose up -d --build
```

Uncomment the `ports:` line in `docker-compose.yml` for direct access, open
`http://localhost:8080`, and sign in as `admin`. Paste a Hugging Face link on
the home page to queue a download.

### Models on a NAS (SMB)

There are two compose files. Pick one:

| File | How the models folder is provided |
|---|---|
| `docker-compose.yml` | A host folder (`MODELS_DIR`): a local disk, or a share you mounted on the host |
| `docker-compose.smb.yml` | Docker mounts the SMB share itself; nothing to set up on the host. Set `NAS_HOST`, `NAS_SHARE`, `NAS_PATH`, `NAS_USERNAME`, `NAS_PASSWORD` |

Either way, the SQLite catalog stays in a local Docker volume. SQLite must not
live on SMB/CIFS.

### Coolify

Step-by-step guide, including domain, TLS and moving an existing catalog:
[docs/DEPLOY-COOLIFY.md](docs/DEPLOY-COOLIFY.md).
For reverse proxies and plain Docker: [docs/DOCKER.md](docs/DOCKER.md).

## Using the mirror

### Hugging Face clients

```bash
export HF_ENDPOINT=https://cf.example.com
hf download google/gemma-4-12B-it

# when tokens are required (internet clients with REQUIRE_TOKENS=lan, or everyone with =all)
export HF_TOKEN=cf_...
```

```python
import os
os.environ["HF_ENDPOINT"] = "https://cf.example.com"
from huggingface_hub import snapshot_download
snapshot_download("google/gemma-4-12B-it")
```

A model must already be in the mirror: add it from the dashboard first.

### Ollama

```bash
ollama pull cf.example.com/<org>/<repo>:<quant>
# plain HTTP on the LAN:
ollama pull --insecure 192.168.1.100:8080/<org>/<repo>:<quant>
```

## Configuration

Environment variables override the config file. Everything has a default.

| Variable | Default | Description |
|---|---|---|
| `COSMICFACE_ADMIN_USERNAME` | `admin` | First admin account (used only while there are no users) |
| `COSMICFACE_ADMIN_PASSWORD` | — | Its password, at least 8 characters |
| `COSMICFACE_ADMIN_PASSWORD_HASH` | — | Alternative: an Argon2 hash from `cosmicface hash-password` |
| `COSMICFACE_HF_TOKEN` | — | Hugging Face token for gated or private repos |
| `COSMICFACE_REQUIRE_TOKENS` | `off` (`lan` in compose) | `off`, `lan` (LAN open, internet needs a token) or `all` |
| `COSMICFACE_TRUSTED_PROXIES` | — (compose: `10.0.0.0/8,172.16.0.0/12`) | Reverse-proxy CIDRs whose `X-Forwarded-For` is trusted |
| `COSMICFACE_PUBLIC_URL` | — | Public address, e.g. `https://cf.example.com` (secure cookies, origin checks) |
| `COSMICFACE_UPDATE_CHECK_HOURS` | `24` | Upstream update check interval; warns only. `0` turns it off |
| `COSMICFACE_DATA_DIR` | compose: `/data/models` | Model store root |
| `COSMICFACE_DB_PATH` | compose: `/data/cosmicface.db` | SQLite catalog; keep it on local storage |
| `COSMICFACE_HOST` / `COSMICFACE_PORT` | `0.0.0.0` / `8080` | Listen address |
| `PUID` / `PGID` | `1000` / `1000` | User the container runs as; must be able to write the models folder |
| `RUST_LOG` | `info,…` | Log level |

## Command line

```bash
cosmicface serve                  # run the server (default)
cosmicface reindex                # rebuild the catalog from the files in the store
cosmicface cleanup-tmp            # remove leftover partial downloads
cosmicface hash-password          # print an Argon2 hash for COSMICFACE_ADMIN_PASSWORD_HASH
```

In Docker, run them in the container (Coolify: the service's **Terminal** tab).
`reindex` reads only the store; it never downloads.

## Security

- Passwords are stored as Argon2 hashes, and session cookies are HMAC-signed.
- API tokens (`cf_…`) are stored only as SHA-256 digests. The full token is
  shown once, when it is created.
- Repo names, revisions and file paths are validated against path traversal.
- The catalog directory and files are created with `0700`/`0600` permissions.
- On a public instance: put CosmicFace behind TLS, set
  `COSMICFACE_REQUIRE_TOKENS=lan` or `all`, and set `COSMICFACE_TRUSTED_PROXIES`
  to your proxy's network.

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## Development

```bash
cargo build --release
cargo test
./target/release/cosmicface serve
```

The workspace is split into crates: `cf-core` (config, catalog), `cf-storage`,
`cf-upstream`, `cf-jobs`, `cf-hfapi`, `cf-ollama`, `cf-auth`, `cf-maint`,
`cf-web` (dashboard) and `cosmicface` (the binary). Design rules for the
dashboard live in [DESIGN.md](DESIGN.md).

## License

[MIT](LICENSE)
