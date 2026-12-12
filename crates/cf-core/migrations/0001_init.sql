-- CosmicFace katalog şeması (SQLite).
-- Idempotent: IF NOT EXISTS ile yeniden uygulanabilir.

CREATE TABLE IF NOT EXISTS repos (
    id          TEXT PRIMARY KEY,             -- "models/org/name" | "datasets/org/name"
    kind        TEXT NOT NULL CHECK (kind IN ('model','dataset')),
    repo_id     TEXT NOT NULL,                -- "org/name"
    upstream_id TEXT,                         -- upstream'deki tam kimlik (gated/renamed)
    revision    TEXT,                         -- son bilinen commit sha
    card_data   TEXT,                         -- lisans vb. (JSON)
    info_json   TEXT,                         -- upstream /api/... cevabı (JSON)
    created_at  INTEGER NOT NULL DEFAULT (strftime('%s','now')),
    fetched_at  INTEGER
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_repos_repo ON repos(kind, repo_id);

CREATE TABLE IF NOT EXISTS blobs (
    sha        TEXT PRIMARY KEY,              -- sha256 (hex)
    size       INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
);

CREATE TABLE IF NOT EXISTS files (
    repo_id   TEXT NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
    path      TEXT NOT NULL,
    size      INTEGER NOT NULL DEFAULT 0,
    blob_sha  TEXT NOT NULL,                  -- depolama blob anahtarı (sha256)
    etag      TEXT,                           -- upstream ETag (LFS: sha256, değil: git sha1)
    is_lfs    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (repo_id, path)
);
CREATE INDEX IF NOT EXISTS idx_files_blob ON files(blob_sha);

CREATE TABLE IF NOT EXISTS downloads (
    id         TEXT PRIMARY KEY,              -- uuid
    repo_id    TEXT NOT NULL REFERENCES repos(id) ON DELETE CASCADE,
    kind       TEXT NOT NULL CHECK (kind IN ('model','dataset')),
    path       TEXT NOT NULL,
    size       INTEGER NOT NULL DEFAULT 0,
    downloaded INTEGER NOT NULL DEFAULT 0,
    status     TEXT NOT NULL DEFAULT 'queued'
               CHECK (status IN ('queued','running','paused','done','failed','cancelled')),
    priority   INTEGER NOT NULL DEFAULT 0,
    speed_bps  REAL NOT NULL DEFAULT 0,
    eta_secs   INTEGER,
    error      TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_downloads_status ON downloads(status);
CREATE UNIQUE INDEX IF NOT EXISTS idx_downloads_active ON downloads(repo_id, path)
    WHERE status IN ('queued','running','paused');

CREATE TABLE IF NOT EXISTS events (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    repo_id TEXT,
    message TEXT NOT NULL,
    at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- 0002: düzenleme (not/etiket/koruma/kısa ad) ve sürüm takibi.
CREATE TABLE IF NOT EXISTS repo_meta_extra (
    repo_id        TEXT PRIMARY KEY,
    notes          TEXT,
    tags           TEXT,                     -- JSON dizi
    pinned         INTEGER NOT NULL DEFAULT 0,
    hidden         INTEGER NOT NULL DEFAULT 0,
    auto_update    INTEGER NOT NULL DEFAULT 0,
    ollama_name    TEXT,                     -- ör. "inkling"
    -- Güncelleme denetimi: upstream'de görülen son commit (repos.revision aynalanan sürümdür).
    latest_sha     TEXT,
    latest_checked INTEGER
);
