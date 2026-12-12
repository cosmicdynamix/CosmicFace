# CosmicFace — Plan

A Hugging Face Hub-compatible model and dataset store running on your own
network. You give the dashboard an HF link; the model/dataset is downloaded and
stored on the NAS. Every service on the network downloads from CosmicFace as if
it were downloading from HF.

**Goal:** stock up on good models and datasets before anonymous downloads from
HF go away, and keep using all of them locally afterwards.

---

## Decisions

| Topic | Decision |
|---|---|
| Language | The whole project in Rust (backend + frontend) |
| Runtime environment | Dev machine for now. Server decision comes later |
| NAS | Synology or QNAP. Configured from the settings screen (SMB) |
| Clients | Unsloth, Strata, Ollama, and anything in general using `huggingface_hub` |
| Scope | Models + datasets |

---

## Architecture

```
                ┌─────────────────── cosmicface (single binary) ───────────────────┐
 Browser ─────▶ │  Web UI (Leptos, SSR + hydrate)                                 │
                │                                                                 │
 HF client ───▶ │  HF-compatible API    /api/models/...  /{repo}/resolve/...      │
 (HF_ENDPOINT)  │                     /api/datasets/... /datasets/{repo}/resolve  │
                │                                                                 │
 Ollama ──────▶ │  OCI registry API   /v2/{repo}/manifests/{tag}, /v2/.../blobs   │
                │                                                                 │
                │  Download engine (tokio workers, persistent queue)              │
                │        │ reqwest ─▶ huggingface.co (token / proxy support)      │
                │        ▼                                                        │
                │  Storage trait ─┬─ LocalPath  (dev folder or mounted SMB)       │
                │                 └─ Smb        (native SMB3, from settings)      │
                │  Catalog: SQLite (sqlx), on local disk                          │
                └─────────────────────────────────────────────────────────────────┘
```

### Cargo workspace

```
crates/
  lf-core/       config, settings, catalog (sqlx/SQLite), domain types
  lf-storage/    Storage trait, blob store, LocalPath + Smb backends
  lf-upstream/   huggingface.co client: repo info, tree, resolve, resume, verification
  lf-jobs/       download queue, workers, progress events (SSE)
  lf-hfapi/      HF-compatible HTTP endpoints (axum)
  lf-ollama/     Ollama / OCI registry endpoints (axum)
  lf-web/        Leptos dashboard
  cosmicface/     binary: ties everything together
```

### Technology

- **HTTP:** axum + tokio + tower-http (Range, compression, trace)
- **Frontend:** Leptos (single binary with the axum integration), SSE for live progress
- **Upstream:** reqwest (rustls, stream, resume with Range), verification with sha2
- **DB:** SQLite + sqlx (migrations). **Never placed on the NAS**; periodic
  backups of it go to the NAS
- **SMB:** first a mounted folder (`LocalPath`). Then a native backend running
  once host/share/user are entered from the settings screen (`smb` crate; its
  maturity to be tested in Phase 1)

---

## Storage layout (on the NAS)

```
<root>/
  blobs/sha256/ab/cd/abcd…            content-addressed, deduplicated files
  repos/{models|datasets}/{org}/{name}/
    refs/main                          → commit sha
    snapshots/<commit>/manifest.json   file path → blob, size, git sha1, lfs oid
    meta/info.json                     upstream API response (card, license, gated, date)
    meta/README.md
  _tmp/                                partial downloads (.incomplete)
  _catalog/                            SQLite backups
```

- For LFS files the blob key = the LFS sha256 oid. **The same sha256 is also used
  as Ollama's blob digest**, meaning a GGUF is stored once and served both through
  the HF API and through Ollama.
- Small non-LFS files (config.json etc.) are also stored by sha256. Git sha1s are
  kept in the manifest (this is HF's `ETag` value).
- Write order: write to `_tmp`, verify the hash, put it in place with an atomic
  `rename`. The manifest is written last. So a half-finished snapshot never
  appears to "exist".
- Old revisions are never deleted. Even if the model is deleted or changed
  upstream, the copy stays with us.
- The catalog can be rebuilt from scratch from the `meta/` + `manifest.json`
  files on the NAS (`cosmicface reindex`).

---

## HF-compatible API

One setting on the client side: `HF_ENDPOINT=http://<cosmicface>:8080`

| Endpoint | Note |
|---|---|
| `GET /api/{models,datasets}/{repo}` | `sha`, `siblings`, `cardData`, `lastModified` … |
| `GET /api/{models,datasets}/{repo}/revision/{rev}` | |
| `GET /api/{models,datasets}/{repo}/tree/{rev}[/{path}]` | `lfs.oid`, `size`, `oid` |
| `POST /api/{models,datasets}/{repo}/paths-info/{rev}` | |
| `HEAD/GET /{repo}/resolve/{rev}/{path}` | Headers: `X-Repo-Commit`, `ETag`, `X-Linked-Etag`, `X-Linked-Size`, `Accept-Ranges` |
| `HEAD/GET /datasets/{repo}/resolve/{rev}/{path}` | |
| `GET /api/whoami-v2` | Fake response so clients that send a token don't break |

- Xet headers are **not returned**; the client falls back to plain HTTP downloads.
- Xet isn't needed upstream either: `huggingface.co/.../resolve/...` keeps working
  with plain HTTP + Range on Xet repos too.
- Verification: integration tests with the real `huggingface_hub`
  (`hf download`, `snapshot_download`), `transformers`, `datasets` and Unsloth
  (Python venv; also runs in CI).

## Ollama support

HF's own Ollama integration (`ollama run hf.co/{user}/{repo}:{quant}`) is an OCI
registry. We imitate the same thing:

```
ollama pull --insecure cosmicface.lan:8080/unsloth/Qwen3-8B-GGUF:Q4_K_M
```

- `GET /v2/{repo}/manifests/{tag}`: the tag (quant name) is mapped to the GGUF
  file, and the manifest is generated on the fly (model layer = GGUF blob,
  template/params layers if needed)
- `GET /v2/{repo}/blobs/sha256:{digest}`: directly from the blob store
- The chat template is read from the GGUF metadata. Details to be researched in
  Phase 3.

---

## Strata support

[Strata](https://github.com/Niko1221/Strata) (C++ inference engine + Python
setup/terminal tools). It downloads models directly from HF `resolve` URLs. What
we saw in its code:

- **It honors `HF_ENDPOINT`** (`terminal/setup.py` → `hf_endpoint()`,
  `tools/mtp_fetch.py`, `tools/quantscope.py`). So
  `HF_ENDPOINT=http://cosmicface.lan:8080 strata launch` is enough. With
  HF_ENDPOINT set, "auto" mode also doesn't switch to ModelScope.
- **Pinned commits:** URLs are of the form
  `.../resolve/<40-char commit sha>/<file>` (`HF_REVISIONS`,
  `terminal/data/*-sources.json`). CosmicFace's `resolve` must also work **with
  a commit sha**. If that commit isn't in stock, it should return 404 or fetch it
  pull-through.
- **Resume with Range and ETag check:** in chunked downloads every response's
  `ETag` must be the same, otherwise Strata says "file changed" and starts over.
  The ETag must be identical across HEAD, GET and Range responses (sha256 for LFS
  files, git sha1 for the others).
- The `quantscope` tool calls `GET /api/models/{repo}/tree/main?recursive=true`.
- Files are also verified with SHA-256 on their side, which matches our
  verification.
- Plain `http` is banned only for **update feeds** (`STRATA_UPDATE_ALLOW_HTTP`).
  Model downloads must work over http on the LAN. To be verified in the Phase 2
  test; if needed, local TLS (rustls + our own CA) will be added to CosmicFace.

**Opportunity: "Stock the Strata package".** A feature that imports Strata's
pinned source lists from the repo (`terminal/data/*-sources.json`,
`tools/release_grid/models.lock.json`). One click, and the packages Strata
recommends land on the NAS at exactly the commits Strata expects. When Strata
releases a new version the list is refreshed and the missing pieces are queued.

---

## Dashboard

- **Add:** paste an HF link (model, dataset, branch, subfolder are parsed),
  preview (file list, total size, license, gated), **file filter** (glob or GGUF
  quant selection), add to queue
- **Queue:** live progress, speed, pause/resume/cancel, errors and retry
- **Catalog:** search, filter (type, org, format, tag), repo detail page (model
  card, files, revisions), copyable usage snippets (HF / Unsloth / Ollama)
- **Settings:**
  - Storage: `LocalPath` | `SMB`. For SMB: preset (Synology / QNAP), host,
    share, subfolder, user, password, **Test connection**, free-space indicator
  - Upstream: HF token (for gated models), HTTP/SOCKS proxy, concurrent download
    count, bandwidth limit
  - Presentation: port, optional access token (within the LAN)
- **System:** NAS usage, integrity audit results, logs

---

## Phases

### Phase 1: Core (dev machine, local folder)
- [ ] Cargo workspace, config, SQLite + migrations
- [ ] `LocalPath` storage + blob store + atomic writes
- [ ] Upstream client: repo info, tree, resumable download, sha256/sha1
      verification, token, proxy
- [ ] Persistent download queue + workers + progress via SSE
- [ ] Leptos dashboard: Add (preview + filter), Queue, Catalog (basic)
- [ ] `cosmicface reindex`

**Done when:** a single quant of a GGUF and one dataset are downloaded from an HF
link, and after a restart the interrupted download resumes where it left off.

### Phase 2: HF compatibility
- [ ] The API endpoints above (models + datasets)
- [ ] `resolve` also works with a commit sha. ETag identical across
      HEAD/GET/Range
- [ ] Python integration tests: `hf download`, `snapshot_download`,
      `transformers`, `datasets.load_dataset`, Unsloth
      `FastLanguageModel.from_pretrained`
- [ ] Strata test: downloading a pinned GGUF package via `HF_ENDPOINT`,
      interrupting and resuming it
- [ ] "Stock the Strata package": importing Strata's pinned source lists

### Phase 3: Ollama + NAS
- [x] OCI registry endpoints, end-to-end test with `ollama pull`
- [ ] ~~GGUF chat template~~ — out of scope: Ollama will not read a model from here
- [x] SMB: cifs mounting on the host + connection test in the panel (Synology/QNAP)

### Phase 4: Automation
- [ ] **Pull-through cache:** fetch and store what's not in stock when requested
      (on/off)
- [ ] **Watch list:** automatically download new repos per org/author by rules
      (e.g. "from unsloth's new GGUFs only Q4_K_M and Q8_0", size budget)
- [x] Upstream update check — **warning only**, no automatic downloads
- [ ] Periodic integrity audit (bitrot), catalog backup

### Phase 5: Expansion (idea pool)
- Upload API: models fine-tuned with Unsloth `push_to_hub` straight into
  CosmicFace
- Second backup target (external disk / second NAS)
- Multi-user and token management
- Docker image + running on Synology/QNAP

---

## Notes and risks

- **License:** CosmicFace should only run on the LAN. Exposing it to the
  internet means redistributing gated/licensed models.
- **Native SMB crate:** Rust SMB3 clients are relatively new. If it falls short,
  the settings screen generates the command/fstab line needed for the mount, and
  we continue with `LocalPath`.
- **Network:** 1 GbE ≈ 110 MB/s. For large models 2.5/10 GbE makes a difference.
- **HF API changes:** `huggingface_hub` versions may ask for new
  fields/endpoints. Integration tests are pinned to specific versions and updated
  regularly.

## Open questions

- Does plain `http` really work without issues with Strata? (To be tested in Phase 2)

---

## Phase 6 — Management (2026-12-11)

- **Rename:** CosmicFace (binary `cosmicface`, config
  `~/.config/cosmicface/cosmicface.toml`, catalog
  `data/_catalog/cosmicface.db`; old LocalFace files are moved automatically).
- **Password:** Argon2 hash + HMAC-signed session cookie. The dashboard is
  protected; the client endpoints (`/api`, `/v2`, `resolve`) are unaffected by
  the password. Lock for 30 s after 5 failed attempts.
- **Deletion:** single file, version (snapshot) and whole repo. A blob leaves
  disk only when its last reference is deleted. Deleting a repo requires typing
  the repo name as confirmation. Active jobs are canceled before deletion.
- **Updates:** comparison with the latest commit on HF; only changed files. Old
  versions are not deleted automatically (Strata asks with the full sha); they
  are deleted manually from the versions tab.
- **Editing:** note, tag, pin, hide, Ollama short name.
- **Maintenance:** orphaned blob cleanup (`/dash/maintenance/prune`).

### User management (2026-12-12)
- **Users + roles:** `users` table (Argon2). `admin` does everything + user
  management; `user` views, downloads, manages their own password/tokens. The
  last admin cannot be deleted/left unprotected. The first-start setup page
  creates the first admin.
- **API tokens:** each user generates/revoke their own. Only the SHA-256 digest
  server-side; `Authorization: Bearer cf_…`. When `auth.require_tokens` is on,
  `/api`, `/v2`, `resolve` return 401 (toggled from the panel,
  `COSMICFACE_REQUIRE_TOKENS`).
- **Session:** `uid.exp.sig` HMAC cookie, key = server secret + the user's
  password hash. When the password changes / the user is deleted / disabled,
  that user's sessions drop immediately.
- The identity logic lives in the `cf-auth` crate (shared by web + HF API + Ollama).

### Decisions (2026-12-11)
- **No automatic updates.** Warning only: once a day (configurable) a
  *read-only* check runs in the background; if there's a new commit a
  badge/notification appears; the user starts the download. Turned off with
  `updates.check_every_hours = 0`. The old "auto-update" flag was removed from
  the UI (the DB column stays for backward compatibility, unused).
- **No model execution.** CosmicFace never runs inference; it only stores and
  serves raw files. The client downloads into its own environment and runs it.
  Therefore the Ollama/GGUF chat template work is out of scope; the OCI endpoints
  stay only for compatibility and will not be developed further.
- **Docker/Coolify:** multi-stage image + compose. The catalog is in a Docker
  volume, models are bound from the host (NAS). Details:
  [docs/DOCKER.md](docs/DOCKER.md).