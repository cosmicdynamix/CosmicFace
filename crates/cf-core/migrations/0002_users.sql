-- Kullanıcılar ve API tokenları (0002).
-- Idempotent: mevcut katalogda yeniden uygulanabilir.

CREATE TABLE IF NOT EXISTS users (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    username      TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,              -- Argon2 PHC
    role          TEXT NOT NULL DEFAULT 'user' CHECK (role IN ('admin','user')),
    disabled      INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL DEFAULT (strftime('%s','now'))
);

CREATE TABLE IF NOT EXISTS api_tokens (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name       TEXT NOT NULL,                 -- "strata", "laptop-ollama"
    token_hash TEXT NOT NULL UNIQUE,          -- sha256(token) hex — düz token saklanmaz
    prefix     TEXT NOT NULL,                 -- ilk 8 karakter, listede tanıma için
    created_at INTEGER NOT NULL DEFAULT (strftime('%s','now')),
    last_used  INTEGER,
    expires_at INTEGER,                       -- null = süresiz
    revoked    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_tokens_user ON api_tokens(user_id);
CREATE INDEX IF NOT EXISTS idx_tokens_hash ON api_tokens(token_hash);
