//! SQLite catalog: repos, files (blob + revision), download jobs, event log.
//!
//! Design decisions:
//! - DB only on local disk; periodic backup under `_catalog/`.
//! - The storage layout is also present on the NAS as JSON (`meta/`, `manifest.json`); if the DB
//!   is lost it can be rebuilt from scratch with `reindex` (see `cf-storage::reindex`).
//! - Connection pool (max 8, WAL): the old single connection (max_connections(1)) queued
//!   panel + worker + auth queries (P3). With WAL, readers don't block the writer;
//!   writes are still serialized, and busy_timeout(30 s) is a safety net for conflicts.

use std::path::Path;
use std::sync::Arc;

use anyhow::Context;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;

use crate::model::*;

#[derive(Clone)]
pub struct Catalog {
    pool: SqlitePool,
}

pub type Result<T> = anyhow::Result<T>;

/// Repo list sort order (fixed whitelist; user input is never embedded into SQL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoSort {
    /// Download date, newest first (default). For repos with no job, the catalog record time.
    Recent,
    /// Name (A→Z, case-insensitive); on ties, org, then id.
    Name,
    /// Maker (A→Z); on ties, by name.
    Maker,
}

impl RepoSort {
    pub fn parse(s: Option<&str>) -> Self {
        match s.map(str::trim) {
            Some("name") => RepoSort::Name,
            Some("maker") => RepoSort::Maker,
            _ => RepoSort::Recent,
        }
    }
}

/// `query_repos` input. Filters are bound (?N), the sort order is picked from the whitelist.
pub struct RepoFilter<'a> {
    pub kind: Option<&'a str>,
    pub q: Option<&'a str>,
    /// Org: exact match, case-insensitive.
    pub org: Option<&'a str>,
    pub sort: RepoSort,
    pub limit: i64,
    pub offset: i64,
}

/// The org part of `repo_id` (before the '/'; the whole string if there is none). `alias` is a fixed literal in internal code.
fn org_expr(alias: &str) -> String {
    format!(
        "CASE WHEN INSTR({a}.repo_id,'/')>0 THEN SUBSTR({a}.repo_id,1,INSTR({a}.repo_id,'/')-1) ELSE {a}.repo_id END",
        a = alias
    )
}

/// The name part of `repo_id` (after the '/'; the whole string if there is none).
fn name_expr(alias: &str) -> String {
    format!(
        "CASE WHEN INSTR({a}.repo_id,'/')>0 THEN SUBSTR({a}.repo_id,INSTR({a}.repo_id,'/')+1) ELSE {a}.repo_id END",
        a = alias
    )
}

/// "Download date": `updated_at` of the most recent `done` job; `fetched_at` if there is no job.
fn last_dl_expr(alias: &str) -> String {
    format!(
        "COALESCE((SELECT MAX(d.updated_at) FROM downloads d WHERE d.repo_id = {a}.id AND d.status = 'done'), {a}.fetched_at)",
        a = alias
    )
}

/// Restricts file/directory permissions (owner only). Silently skips on unsupported platforms;
/// failure is logged as a warning but does not block startup (read-only mounts etc.).
fn restrict_mode(path: &Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)) {
            if path.exists() {
                tracing::warn!(path = %path.display(), mode = format!("{mode:o}"), "could not restrict permissions: {e}");
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

const SCHEMA: &str = concat!(
    include_str!("../migrations/0001_init.sql"),
    "\n",
    include_str!("../migrations/0002_users.sql"),
    "\n",
    include_str!("../migrations/0003_catalog_indexes.sql"),
);

/// One downloaded version of a repo (a GGUF quant, a safetensors sub-folder), see
/// [`crate::util::variant_of`]. `total_*` counts every file of the version in the
/// catalog, `stored_*` only the ones whose blob is on disk — a version that is
/// partly downloaded (`stored_files < total_files`) is what makes the card look
/// broken, so the UI shows both numbers.
#[derive(serde::Serialize, Clone, Debug)]
pub struct Variant {
    pub name: String,
    pub stored_files: i64,
    pub total_files: i64,
    pub stored_size: i64,
    pub total_size: i64,
}

impl Catalog {
    /// Opens the database, applies the schema, sets WAL + foreign keys.
    pub async fn open(path: &Path) -> Result<Arc<Self>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("catalog directory: {}", parent.display()))?;
            restrict_mode(parent, 0o700);
        }
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true)
            .busy_timeout(std::time::Duration::from_secs(30))
            .synchronous(sqlx::sqlite::SqliteSynchronous::Normal);
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(opts)
            .await
            .with_context(|| format!("could not open SQLite: {}", path.display()))?;
        sqlx::raw_sql(SCHEMA)
            .execute(&pool)
            .await
            .context("could not apply schema")?;
        // The DB holds password digests, SHA-256 token digests and the session secret;
        // WAL/SHM files contain the same data. The files must be readable only by their owner:
        // otherwise anyone who can read the DB could forge a session cookie for any user.
        restrict_mode(path, 0o600);
        for suffix in ["-wal", "-shm"] {
            let mut p = path.as_os_str().to_os_string();
            p.push(suffix);
            restrict_mode(Path::new(&p), 0o600);
        }
        tracing::info!(path = %path.display(), "catalog ready");
        Ok(Arc::new(Catalog { pool }))
    }

    /// Tests the connection pool (health check).
    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    // ------------------------------------------------------------------ repos

    pub async fn upsert_repo(&self, r: &Repo) -> Result<()> {
        sqlx::query(
            "INSERT INTO repos (id, kind, repo_id, upstream_id, revision, card_data, info_json, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, strftime('%s','now'))
             ON CONFLICT(id) DO UPDATE SET
               revision = COALESCE(excluded.revision, repos.revision),
               card_data = COALESCE(excluded.card_data, repos.card_data),
               info_json = COALESCE(excluded.info_json, repos.info_json),
               fetched_at = excluded.fetched_at",
        )
        .bind(&r.id)
        .bind(r.kind.as_str())
        .bind(&r.repo_id)
        .bind(&r.upstream_id)
        .bind(&r.revision)
        .bind(&r.card_data)
        .bind(&r.info_json)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_repo(&self, id: &str) -> Result<Option<Repo>> {
        let row = sqlx::query_as::<_, RepoRow>(
            "SELECT r.*, COUNT(f.path) AS file_count, COALESCE(SUM(f.size),0) AS total_size,
                    COUNT(b.sha) AS stored_count, COALESCE(SUM(CASE WHEN b.sha IS NOT NULL THEN f.size END),0) AS stored_size,
                    (SELECT status FROM downloads d WHERE d.repo_id = r.id AND d.status IN ('queued','running') LIMIT 1) AS active_job,
                    (SELECT MAX(d.updated_at) FROM downloads d WHERE d.repo_id = r.id AND d.status = 'done') AS last_downloaded_at
             FROM repos r LEFT JOIN files f ON f.repo_id = r.id LEFT JOIN blobs b ON b.sha = f.blob_sha
             WHERE r.id = ?1 GROUP BY r.id",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Repo::from))
    }

    pub async fn list_repos(&self, kind: Option<&str>, q: Option<&str>, limit: i64, offset: i64) -> Result<Vec<Repo>> {
        let f = RepoFilter { kind, q, org: None, sort: RepoSort::Recent, limit, offset };
        Ok(self.query_repos(&f).await?.0)
    }

    /// Filtered/sorted/paginated repo query: `(page, total)`.
    ///
    /// The P3 note is kept: aggregation is done with correlated subqueries, for the rows ON THE
    /// PAGE only (the old query that GROUP BY'd the whole `files`×`blobs` table is gone). The
    /// subqueries use the `files(repo_id, path)` primary key, the `blobs` PK and the
    /// `idx_downloads_repo_done` index. The sort key is picked from a fixed whitelist (`RepoSort`);
    /// user input is never embedded into the SQL text, all values are bound (?N).
    pub async fn query_repos(&self, f: &RepoFilter<'_>) -> Result<(Vec<Repo>, i64)> {
        let (mut cond, mut args): (Vec<String>, Vec<String>) = (vec![], vec![]);
        if let Some(k) = f.kind {
            cond.push(format!("r.kind = ?{}", args.len() + 1));
            args.push(k.to_string());
        }
        if let Some(q) = f.q.filter(|q| !q.is_empty()) {
            cond.push(format!(
                "(r.repo_id LIKE ?{} OR r.repo_id LIKE ?{} COLLATE NOCASE)",
                args.len() + 1,
                args.len() + 2
            ));
            args.push(format!("%{q}%"));
            args.push(format!("%{q}%"));
        }
        if let Some(org) = f.org.filter(|s| !s.is_empty()) {
            // Org: exact match, case-insensitive (the part of repo_id before the '/').
            cond.push(format!("({}) COLLATE NOCASE = ?{}", org_expr("r"), args.len() + 1));
            args.push(org.to_string());
        }
        let where_sql = if cond.is_empty() { String::new() } else { format!(" WHERE {}", cond.join(" AND ")) };

        // Total (for pagination): same conditions, COUNT.
        let count_sql = format!("SELECT COUNT(*) FROM repos r{where_sql}");
        let mut qc = sqlx::query_as::<_, (i64,)>(&count_sql);
        for a in &args {
            qc = qc.bind(a);
        }
        let total: (i64,) = qc.fetch_one(&self.pool).await?;

        // ORDER BY: fixed whitelist (no user input).
        let order = match f.sort {
            RepoSort::Recent => format!("{} DESC, r.id DESC", last_dl_expr("r")),
            RepoSort::Name => format!(
                "{} COLLATE NOCASE ASC, {} COLLATE NOCASE ASC, r.id ASC",
                name_expr("r"),
                org_expr("r")
            ),
            RepoSort::Maker => format!(
                "{} COLLATE NOCASE ASC, {} COLLATE NOCASE ASC, r.id ASC",
                org_expr("r"),
                name_expr("r")
            ),
        };

        // All placeholders are EXPLICITLY numbered (?N): mixing `?1` with anonymous `?`
        // conflicts in SQLite (LIMIT was taking the kind parameter and giving "datatype
        // mismatch" — a fix for a hidden bug in the old code). LIMIT/OFFSET bound as integers.
        let sql = format!(
            "SELECT r.id, r.kind, r.repo_id, r.upstream_id, r.revision, r.card_data, r.info_json, r.fetched_at,
                    (SELECT COUNT(*) FROM files f WHERE f.repo_id = r.id) AS file_count,
                    (SELECT COALESCE(SUM(f.size),0) FROM files f WHERE f.repo_id = r.id) AS total_size,
                    (SELECT COUNT(*) FROM files f JOIN blobs b ON b.sha = f.blob_sha WHERE f.repo_id = r.id) AS stored_count,
                    (SELECT COALESCE(SUM(f.size),0) FROM files f JOIN blobs b ON b.sha = f.blob_sha WHERE f.repo_id = r.id) AS stored_size,
                    (SELECT status FROM downloads d WHERE d.repo_id = r.id AND d.status IN ('queued','running') LIMIT 1) AS active_job,
                    {} AS last_downloaded_at
             FROM repos r{where_sql} ORDER BY {order} LIMIT ?{} OFFSET ?{}",
            last_dl_expr("r"),
            args.len() + 1,
            args.len() + 2,
        );
        let mut qb = sqlx::query_as::<_, RepoRow>(&sql);
        for a in &args {
            qb = qb.bind(a);
        }
        let rows = qb.bind(f.limit).bind(f.offset).fetch_all(&self.pool).await?;
        Ok((rows.into_iter().map(Repo::from).collect(), total.0))
    }

    /// Makers (HF orgs): ordered by repo count descending, on ties by name.
    /// Storage size per org is computed with a correlated subquery (files PK prefix + blobs PK);
    /// `last_downloaded_at` is the most recent done job among the org's repos (or fetched_at).
    pub async fn list_makers(&self) -> Result<Vec<Maker>> {
        let sql = format!(
            "SELECT m.org, m.repo_count,
                    COALESCE((SELECT SUM(f.size) FROM files f JOIN blobs b ON b.sha = f.blob_sha
                              WHERE f.repo_id IN (SELECT r2.id FROM repos r2 WHERE {oe2} = m.org COLLATE NOCASE)), 0) AS stored_size,
                    m.last_at AS last_downloaded_at
             FROM (
               SELECT org, COUNT(*) AS repo_count, MAX(last_at) AS last_at
               FROM (
                 SELECT {oe} AS org,
                        COALESCE((SELECT MAX(d.updated_at) FROM downloads d WHERE d.repo_id = r.id AND d.status = 'done'),
                                 r.fetched_at, 0) AS last_at
                 FROM repos r
               )
               GROUP BY 1
             ) m
             ORDER BY m.repo_count DESC, m.org COLLATE NOCASE ASC",
            oe = org_expr("r"),
            oe2 = org_expr("r2"),
        );
        #[derive(sqlx::FromRow)]
        struct MRow {
            org: String,
            repo_count: i64,
            stored_size: i64,
            last_downloaded_at: Option<i64>,
        }
        let rows = sqlx::query_as::<_, MRow>(&sql).fetch_all(&self.pool).await?;
        Ok(rows
            .into_iter()
            .map(|r| Maker {
                org: r.org,
                repo_count: r.repo_count,
                stored_size: r.stored_size.max(0) as u64,
                last_downloaded_at: r.last_downloaded_at,
            })
            .collect())
    }

    pub async fn count_repos(&self) -> Result<i64> {
        let n: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM repos")
            .fetch_one(&self.pool)
            .await?;
        Ok(n.0)
    }

    pub async fn delete_repo(&self, id: &str) -> Result<bool> {
        // ON DELETE CASCADE: files, downloads, events
        let res = sqlx::query("DELETE FROM repos WHERE id = ?1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    /// Repos in stock (for storage usage).
    pub async fn repo_stats(&self) -> Result<Vec<(String, i64)>> {
        #[derive(sqlx::FromRow)]
        struct Row {
            id: String,
            total: i64,
        }
        let rows = sqlx::query_as::<_, Row>(
            "SELECT r.id, COALESCE(SUM(f.size),0) AS total FROM repos r LEFT JOIN files f ON f.repo_id=r.id GROUP BY r.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| (r.id, r.total)).collect())
    }

    // ------------------------------------------------------------------- files

    pub async fn upsert_files(&self, repo: &str, files: &[FileRow]) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        for f in files {
            sqlx::query(
                "INSERT INTO files (repo_id, path, size, blob_sha, etag, is_lfs)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(repo_id, path) DO UPDATE SET
                   size=excluded.size, blob_sha=excluded.blob_sha, etag=excluded.etag, is_lfs=excluded.is_lfs",
            )
            .bind(repo)
            .bind(&f.path)
            .bind(f.size as i64)
            .bind(&f.blob_sha)
            .bind(&f.etag)
            .bind(f.is_lfs)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn get_file(&self, repo: &str, path: &str) -> Result<Option<File>> {
        let row = sqlx::query_as::<_, FileRow2>(
            "SELECT repo_id, path, size, blob_sha, etag, is_lfs,
                    EXISTS(SELECT 1 FROM blobs b WHERE b.sha = files.blob_sha) AS stored
             FROM files WHERE repo_id = ?1 AND path = ?2",
        )
        .bind(repo)
        .bind(path)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| File {
            repo_id: r.repo_id,
            path: r.path,
            size: r.size as u64,
            blob_sha: r.blob_sha,
            etag: r.etag,
            is_lfs: r.is_lfs,
            stored: r.stored,
        }))
    }

    pub async fn list_files(&self, repo: &str) -> Result<Vec<File>> {
        let rows = sqlx::query_as::<_, FileRow2>(
            "SELECT repo_id, path, size, blob_sha, etag, is_lfs,
                    EXISTS(SELECT 1 FROM blobs b WHERE b.sha = files.blob_sha) AS stored
             FROM files WHERE repo_id = ?1 ORDER BY path",
        )
        .bind(repo)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| File {
                repo_id: r.repo_id,
                path: r.path,
                size: r.size as u64,
                blob_sha: r.blob_sha,
                etag: r.etag,
                is_lfs: r.is_lfs,
                stored: r.stored,
            })
            .collect())
    }

    /// Downloaded versions per repo: the files of `repo_ids` (the `repos.id` values)
    /// grouped by [`crate::util::variant_of`], keeping only the versions that are
    /// already on disk, biggest stored size first. Repos without any stored version
    /// are missing from the map.
    ///
    /// One query for the whole page (no N+1): `files(repo_id, path)` is the primary key
    /// and the `EXISTS` probe hits the `blobs` primary key. As in `query_repos`, every
    /// placeholder is explicitly numbered (?N) — SQLite does not allow mixing `?1` with
    /// anonymous `?` in one statement.
    pub async fn repo_variants(
        &self,
        repo_ids: &[String],
    ) -> Result<std::collections::HashMap<String, Vec<Variant>>> {
        use std::collections::HashMap;
        let mut out: HashMap<String, Vec<Variant>> = HashMap::new();
        if repo_ids.is_empty() {
            return Ok(out); // `IN ()` is a syntax error; nothing to ask for.
        }

        #[derive(sqlx::FromRow)]
        struct FileVariant {
            repo_id: String,
            path: String,
            size: i64,
            stored: i64,
        }

        let placeholders = (1..=repo_ids.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
        let sql = format!(
            "SELECT f.repo_id, f.path, f.size,
                    EXISTS(SELECT 1 FROM blobs b WHERE b.sha = f.blob_sha) AS stored
             FROM files f WHERE f.repo_id IN ({placeholders})"
        );
        let mut q = sqlx::query_as::<_, FileVariant>(&sql);
        for id in repo_ids {
            q = q.bind(id);
        }
        let rows = q.fetch_all(&self.pool).await?;

        #[derive(Default)]
        struct Acc {
            stored_files: i64,
            total_files: i64,
            stored_size: i64,
            total_size: i64,
        }

        // Grouping happens in Rust: the version name is a file-name rule (see util::variant_of),
        // not something SQL can express.
        let mut grouped: HashMap<(String, String), Acc> = HashMap::new();
        for r in rows {
            let Some(name) = crate::util::variant_of(&r.path) else { continue };
            let e = grouped.entry((r.repo_id.clone(), name)).or_default();
            e.total_files += 1;
            e.total_size += r.size;
            if r.stored != 0 {
                e.stored_files += 1;
                e.stored_size += r.size;
            }
        }
        for ((repo, name), a) in grouped {
            if a.stored_files == 0 {
                continue; // never downloaded: no chip for it.
            }
            out.entry(repo).or_default().push(Variant {
                name,
                stored_files: a.stored_files,
                total_files: a.total_files,
                stored_size: a.stored_size,
                total_size: a.total_size,
            });
        }
        for v in out.values_mut() {
            // Biggest first; the name breaks ties so the card order is stable across requests.
            v.sort_by(|a, b| b.stored_size.cmp(&a.stored_size).then_with(|| a.name.cmp(&b.name)));
        }
        Ok(out)
    }

    pub async fn ensure_blob(&self, sha: &str, size: i64) -> Result<()> {
        sqlx::query("INSERT OR IGNORE INTO blobs (sha, size) VALUES (?1, ?2)")
            .bind(sha)
            .bind(size)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Total bytes in storage (sum of blobs).
    // ------------------------------------------------------------------- edits

    pub async fn get_extra(&self, repo_id: &str) -> Result<crate::model::RepoExtra> {
        #[derive(sqlx::FromRow)]
        struct ExtraRow {
            notes: Option<String>,
            tags: Option<String>,
            pinned: i64,
            hidden: i64,
            auto_update: i64,
            ollama_name: Option<String>,
            latest_sha: Option<String>,
            latest_checked: Option<i64>,
        }
        let row = sqlx::query_as::<_, ExtraRow>(
            "SELECT notes, tags, pinned, hidden, auto_update, ollama_name, latest_sha, latest_checked
             FROM repo_meta_extra WHERE repo_id = ?1",
        )
        .bind(repo_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match row {
            None => RepoExtra::default(),
            Some(r) => RepoExtra {
                notes: r.notes,
                tags: r
                    .tags
                    .as_deref()
                    .and_then(|t| serde_json::from_str::<Vec<String>>(t).ok())
                    .unwrap_or_default(),
                pinned: r.pinned != 0,
                hidden: r.hidden != 0,
                auto_update: r.auto_update != 0,
                ollama_name: r.ollama_name,
                latest_sha: r.latest_sha,
                latest_checked: r.latest_checked,
            },
        })
    }

    pub async fn set_extra(&self, repo_id: &str, x: &crate::model::RepoExtra) -> Result<()> {
        sqlx::query(
            "INSERT INTO repo_meta_extra (repo_id, notes, tags, pinned, hidden, auto_update, ollama_name, latest_sha, latest_checked)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(repo_id) DO UPDATE SET
               notes=excluded.notes, tags=excluded.tags, pinned=excluded.pinned, hidden=excluded.hidden,
               auto_update=excluded.auto_update, ollama_name=excluded.ollama_name,
               latest_sha=COALESCE(excluded.latest_sha, repo_meta_extra.latest_sha),
               latest_checked=COALESCE(excluded.latest_checked, repo_meta_extra.latest_checked)",
        )
        .bind(repo_id)
        .bind(&x.notes)
        .bind(serde_json::to_string(&x.tags).unwrap_or_else(|_| "[]".into()))
        .bind(x.pinned as i64)
        .bind(x.hidden as i64)
        .bind(x.auto_update as i64)
        .bind(&x.ollama_name)
        .bind(&x.latest_sha)
        .bind(x.latest_checked)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Writes the update check result (changes only this).
    pub async fn set_latest(&self, repo_id: &str, sha: Option<&str>, checked: i64) -> Result<()> {
        sqlx::query(
            "INSERT INTO repo_meta_extra (repo_id, latest_sha, latest_checked) VALUES (?1, ?2, ?3)
             ON CONFLICT(repo_id) DO UPDATE SET latest_sha=?2, latest_checked=?3",
        )
        .bind(repo_id)
        .bind(sha)
        .bind(checked)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Repo ids that have the given Ollama short name (e.g. "inkling"); the last
    /// part of the repo name also matches (e.g. "Inkling-2-Mini-GSQ-RCO-GGUF").
    pub async fn repo_ids_for_alias(&self, alias: &str) -> Result<Vec<String>> {
        let a = alias.to_ascii_lowercase();
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
            "SELECT r.id, r.repo_id, x.ollama_name FROM repos r
             LEFT JOIN repo_meta_extra x ON x.repo_id = r.id
             WHERE r.kind = 'model'",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .filter(|(_, repo_id, alias_col)| {
                let short = repo_id.rsplit('/').next().unwrap_or(repo_id).to_ascii_lowercase();
                alias_col.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&a)) || short == a
            })
            .map(|(id, _, _)| id)
            .collect())
    }

    pub async fn all_extras(&self) -> Result<Vec<(String, crate::model::RepoExtra)>> {
        // P3: single query (the old one was N+1: a separate query per repo). LEFT JOIN — repos
        // without an extras row come back with the default RepoExtra (same semantics as get_extra).
        #[derive(sqlx::FromRow)]
        struct ExtraRow {
            id: String,
            notes: Option<String>,
            tags: Option<String>,
            pinned: Option<i64>,
            hidden: Option<i64>,
            auto_update: Option<i64>,
            ollama_name: Option<String>,
            latest_sha: Option<String>,
            latest_checked: Option<i64>,
        }
        let rows = sqlx::query_as::<_, ExtraRow>(
            "SELECT r.id, x.notes, x.tags, x.pinned, x.hidden, x.auto_update, x.ollama_name, x.latest_sha, x.latest_checked
             FROM repos r LEFT JOIN repo_meta_extra x ON x.repo_id = r.id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| {
                let x = crate::model::RepoExtra {
                    notes: r.notes,
                    tags: r
                        .tags
                        .as_deref()
                        .and_then(|t| serde_json::from_str::<Vec<String>>(t).ok())
                        .unwrap_or_default(),
                    pinned: r.pinned.unwrap_or(0) != 0,
                    hidden: r.hidden.unwrap_or(0) != 0,
                    auto_update: r.auto_update.unwrap_or(0) != 0,
                    ollama_name: r.ollama_name,
                    latest_sha: r.latest_sha,
                    latest_checked: r.latest_checked,
                };
                (r.id, x)
            })
            .collect())
    }

    /// Moves the repo to the revision it mirrors (after an update).
    pub async fn set_revision(&self, id: &str, sha: &str) -> Result<()> {
        sqlx::query("UPDATE repos SET revision=?2, fetched_at=strftime('%s','now') WHERE id=?1")
            .bind(id)
            .bind(sha)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Sets `fetched_at` (unix seconds) explicitly. Used by `reindex`, where the
    /// download date is the newest blob mtime on disk, not the reindex time.
    /// A `done` job still wins: `last_downloaded_at` COALESCEs over it.
    pub async fn set_fetched_at(&self, id: &str, at: i64) -> Result<()> {
        sqlx::query("UPDATE repos SET fetched_at=?2 WHERE id=?1")
            .bind(id)
            .bind(at)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Deletes a file record (a single file in the repo / old revision cleanup).
    pub async fn delete_file(&self, repo: &str, path: &str) -> Result<bool> {
        let r = sqlx::query("DELETE FROM files WHERE repo_id=?1 AND path=?2")
            .bind(repo)
            .bind(path)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// How many file records reference a blob (shared blob counting).
    pub async fn blob_refs(&self, sha: &str) -> Result<i64> {
        let n: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM files WHERE blob_sha=?1")
            .bind(sha)
            .fetch_one(&self.pool)
            .await?;
        Ok(n.0)
    }

    /// Deletes blobs that no file uses anymore from the `blobs` table; returns the sha list.
    pub async fn prune_blobs(&self) -> Result<Vec<String>> {
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT sha FROM blobs b WHERE NOT EXISTS (SELECT 1 FROM files f WHERE f.blob_sha = b.sha)",
        )
        .fetch_all(&self.pool)
        .await?;
        let list: Vec<String> = rows.into_iter().map(|(s,)| s).collect();
        for sha in &list {
            sqlx::query("DELETE FROM blobs WHERE sha=?1").bind(sha).execute(&self.pool).await?;
        }
        Ok(list)
    }

    pub async fn stored_bytes(&self) -> Result<i64> {
        let n: (i64,) = sqlx::query_as("SELECT COALESCE(SUM(size),0) FROM blobs")
            .fetch_one(&self.pool)
            .await?;
        Ok(n.0)
    }

    // ------------------------------------------------------------------- jobs

    pub async fn create_job(&self, j: &Job) -> Result<()> {
        sqlx::query(
            "INSERT INTO downloads (id, repo_id, kind, path, size, status, priority, error, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, strftime('%s','now'), strftime('%s','now'))",
        )
        .bind(&j.id)
        .bind(&j.repo_id)
        .bind(j.kind.as_str())
        .bind(&j.path)
        .bind(j.size.unwrap_or(0) as i64)
        .bind(j.status.as_str())
        .bind(j.priority)
        .bind(&j.error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn update_job_progress(&self, id: &str, downloaded: i64, speed: f64, eta_secs: Option<i64>) -> Result<()> {
        sqlx::query(
            "UPDATE downloads SET downloaded = ?2, speed_bps = ?3, eta_secs = ?4,
                    updated_at = strftime('%s','now')
             WHERE id = ?1 AND status = 'running'",
        )
        .bind(id)
        .bind(downloaded)
        .bind(speed)
        .bind(eta_secs)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The status transition is applied only if the job is in one of the `from` statuses (race-safe).
    /// E.g. the worker writes `running → done`; if the user cancelled in between, `cancelled` is kept.
    /// True if the transition happened.
    pub async fn transition_job(&self, id: &str, from: &[&str], to: &str, error: Option<&str>) -> Result<bool> {
        let placeholders = (0..from.len()).map(|i| format!("?{}", i + 4)).collect::<Vec<_>>().join(",");
        let sql = format!(
            "UPDATE downloads SET status = ?2, error = ?3, speed_bps = 0, updated_at = strftime('%s','now')
             WHERE id = ?1 AND status IN ({placeholders})"
        );
        let mut q = sqlx::query(&sql).bind(id).bind(to).bind(error);
        for f in from {
            q = q.bind(*f);
        }
        Ok(q.execute(&self.pool).await?.rows_affected() > 0)
    }

    pub async fn finish_job(&self, id: &str, status: &str, error: Option<&str>) -> Result<()> {
        sqlx::query(
            "UPDATE downloads SET status = ?2, error = ?3, updated_at = strftime('%s','now') WHERE id = ?1",
        )
        .bind(id)
        .bind(status)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn get_job(&self, id: &str) -> Result<Option<Job>> {
        let row = sqlx::query_as::<_, JobRow>("SELECT * FROM downloads WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(Job::from))
    }

    /// Running/queued jobs + most recently completed ones (dashboard).
    pub async fn list_jobs(&self, limit: i64) -> Result<Vec<Job>> {
        let rows = sqlx::query_as::<_, JobRow>(
            "SELECT d.* FROM downloads d
             ORDER BY CASE d.status WHEN 'running' THEN 0 WHEN 'queued' THEN 1 WHEN 'paused' THEN 2 ELSE 3 END,
                      d.created_at DESC LIMIT ?1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Job::from).collect())
    }

    pub async fn active_job_counts(&self) -> Result<(i64, i64)> {
        let row: (i64, i64) = sqlx::query_as(
            "SELECT SUM(status='queued'), SUM(status='running') FROM downloads",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(row)
    }

    /// Recover persistent jobs (after a crash): 'running' → 'queued'.
    pub async fn recover_running_jobs(&self) -> Result<u64> {
        let res = sqlx::query("UPDATE downloads SET status='queued', updated_at=strftime('%s','now') WHERE status='running'")
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected())
    }

    /// Is there a pending/in-progress job for the same (repo, path) (duplicate queue protection).
    /// The active (queued/running/paused) job for a (repo, path) — at most one via the unique partial index.
    pub async fn find_active_job(&self, repo: &str, path: &str) -> Result<Option<Job>> {
        let row = sqlx::query_as::<_, JobRow>(
            "SELECT * FROM downloads WHERE repo_id=?1 AND path=?2 AND status IN ('queued','running','paused') LIMIT 1",
        )
        .bind(repo)
        .bind(path)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Job::from))
    }

    // ------------------------------------------------------------------- events

    pub async fn push_event(&self, repo: Option<&str>, msg: &str) -> Result<()> {
        sqlx::query("INSERT INTO events (repo_id, message, at) VALUES (?1, ?2, strftime('%s','now'))")
            .bind(repo)
            .bind(msg)
            .execute(&self.pool)
            .await?;
        // log trimming: keep the last 500
        sqlx::query(
            "DELETE FROM events WHERE id NOT IN (SELECT id FROM events ORDER BY id DESC LIMIT 500)",
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn recent_events(&self, limit: i64) -> Result<Vec<(i64, Option<String>, String)>> {
        let rows = sqlx::query_as::<_, EventRow>(
            "SELECT at, repo_id, message FROM events ORDER BY id DESC LIMIT ?1",
        )
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| (r.at, r.repo_id, r.message)).collect())
    }

    // ------------------------------------------------------------------- settings key

    pub async fn get_kv(&self, key: &str) -> Result<Option<String>> {
        let row: Option<(String,)> = sqlx::query_as("SELECT value FROM settings WHERE key = ?1")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.map(|r| r.0))
    }

    pub async fn set_kv(&self, key: &str, value: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        )
        .bind(key)
        .bind(value)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // ------------------------------------------------------------- users

    pub async fn count_users(&self) -> Result<i64> {
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users").fetch_one(&self.pool).await?;
        Ok(n)
    }

    pub async fn list_users(&self) -> Result<Vec<User>> {
        let rows = sqlx::query_as::<_, UserRow>(
            "SELECT id, username, password_hash, role, disabled, created_at FROM users ORDER BY username",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn get_user_by_name(&self, username: &str) -> Result<Option<User>> {
        let row = sqlx::query_as::<_, UserRow>(
            "SELECT id, username, password_hash, role, disabled, created_at FROM users WHERE username = ?1",
        )
        .bind(username)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    pub async fn get_user(&self, id: i64) -> Result<Option<User>> {
        let row = sqlx::query_as::<_, UserRow>(
            "SELECT id, username, password_hash, role, disabled, created_at FROM users WHERE id = ?1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(Into::into))
    }

    pub async fn create_user(&self, username: &str, password_hash: &str, role: Role) -> Result<i64> {
        let r = sqlx::query("INSERT INTO users (username, password_hash, role) VALUES (?1, ?2, ?3)")
            .bind(username)
            .bind(password_hash)
            .bind(role.as_str())
            .execute(&self.pool)
            .await?;
        Ok(r.last_insert_rowid())
    }

    /// Updates user fields (only the ones given).
    pub async fn update_user(
        &self,
        id: i64,
        password_hash: Option<&str>,
        role: Option<Role>,
        disabled: Option<bool>,
    ) -> Result<()> {
        if let Some(h) = password_hash {
            sqlx::query("UPDATE users SET password_hash = ?1 WHERE id = ?2")
                .bind(h)
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        if let Some(r) = role {
            sqlx::query("UPDATE users SET role = ?1 WHERE id = ?2")
                .bind(r.as_str())
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        if let Some(d) = disabled {
            sqlx::query("UPDATE users SET disabled = ?1 WHERE id = ?2")
                .bind(d as i64)
                .bind(id)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }

    pub async fn count_admins(&self) -> Result<i64> {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM users WHERE role = 'admin' AND disabled = 0",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(n)
    }

    /// Deletes the user together with their tokens.
    pub async fn delete_user(&self, id: i64) -> Result<()> {
        sqlx::query("DELETE FROM users WHERE id = ?1").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    // ------------------------------------------------------------- API tokens

    pub async fn list_tokens(&self, user_id: i64) -> Result<Vec<ApiToken>> {
        let rows = sqlx::query_as::<_, TokenRow>(
            "SELECT id, user_id, name, prefix, created_at, last_used, expires_at, revoked
             FROM api_tokens WHERE user_id = ?1 ORDER BY id DESC",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(Into::into).collect())
    }

    pub async fn create_token(
        &self,
        user_id: i64,
        name: &str,
        token_hash: &str,
        prefix: &str,
        expires_at: Option<i64>,
    ) -> Result<i64> {
        let r = sqlx::query(
            "INSERT INTO api_tokens (user_id, name, token_hash, prefix, expires_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(user_id)
        .bind(name)
        .bind(token_hash)
        .bind(prefix)
        .bind(expires_at)
        .execute(&self.pool)
        .await?;
        Ok(r.last_insert_rowid())
    }

    /// Revokes a token; only its owner can revoke it.
    pub async fn revoke_token(&self, user_id: i64, token_id: i64) -> Result<bool> {
        let r = sqlx::query("UPDATE api_tokens SET revoked = 1 WHERE id = ?1 AND user_id = ?2")
            .bind(token_id)
            .bind(user_id)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// Finds a valid token from its hash and updates the `last_used` field.
    pub async fn lookup_token(&self, token_hash: &str) -> Result<Option<(User, i64)>> {
        let row = sqlx::query_as::<_, (i64, i64, i64)>(
            "SELECT t.id, u.id, u.disabled FROM api_tokens t
             JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?1 AND t.revoked = 0
               AND (t.expires_at IS NULL OR t.expires_at > CAST(strftime('%s','now') AS INTEGER))",
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await?;
        let Some((token_id, user_id, disabled)) = row else { return Ok(None) };
        if disabled != 0 {
            return Ok(None);
        }
        let Some(user) = self.get_user(user_id).await? else { return Ok(None) };
        let _ = sqlx::query("UPDATE api_tokens SET last_used = strftime('%s','now') WHERE id = ?1")
            .bind(token_id)
            .execute(&self.pool)
            .await;
        Ok(Some((user, token_id)))
    }

    /// Whether token verification is required (yes if at least one active token exists).
    pub async fn active_token_count(&self) -> Result<i64> {
        let (n,): (i64,) = sqlx::query_as(
            "SELECT COUNT(*) FROM api_tokens
             WHERE revoked = 0 AND (expires_at IS NULL OR expires_at > CAST(strftime('%s','now') AS INTEGER))",
        )
        .fetch_one(&self.pool)
        .await?;
        Ok(n)
    }

    /// Creates the first user **atomically**: inserts if the `users` table is empty, `Ok(None)` if not.
    ///
    /// Single statement `INSERT … SELECT … WHERE NOT EXISTS`: the SQLite write lock prevents
    /// two concurrent first-time setups (STATUS #8) from producing two admins — the second
    /// statement takes the lock after the first, sees the table full and inserts no row.
    pub async fn create_user_if_absent(
        &self,
        username: &str,
        password_hash: &str,
        role: Role,
    ) -> Result<Option<i64>> {
        let r = sqlx::query(
            "INSERT INTO users (username, password_hash, role)
             SELECT ?1, ?2, ?3
             WHERE NOT EXISTS (SELECT 1 FROM users)",
        )
        .bind(username)
        .bind(password_hash)
        .bind(role.as_str())
        .execute(&self.pool)
        .await?;
        if r.rows_affected() == 0 {
            return Ok(None);
        }
        Ok(Some(r.last_insert_rowid() as i64))
    }
}

// ---------------------------------------------------------------------- row types

#[derive(sqlx::FromRow)]
struct UserRow {
    id: i64,
    username: String,
    password_hash: String,
    role: String,
    disabled: i64,
    created_at: i64,
}

impl From<UserRow> for User {
    fn from(r: UserRow) -> Self {
        User {
            id: r.id,
            username: r.username,
            password_hash: r.password_hash,
            role: Role::from_str(&r.role),
            disabled: r.disabled != 0,
            created_at: r.created_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct TokenRow {
    id: i64,
    user_id: i64,
    name: String,
    prefix: String,
    created_at: i64,
    last_used: Option<i64>,
    expires_at: Option<i64>,
    revoked: i64,
}

impl From<TokenRow> for ApiToken {
    fn from(r: TokenRow) -> Self {
        ApiToken {
            id: r.id,
            user_id: r.user_id,
            name: r.name,
            prefix: r.prefix,
            created_at: r.created_at,
            last_used: r.last_used,
            expires_at: r.expires_at,
            revoked: r.revoked != 0,
        }
    }
}

#[derive(sqlx::FromRow)]
struct RepoRow {
    id: String,
    kind: String,
    repo_id: String,
    upstream_id: Option<String>,
    revision: Option<String>,
    card_data: Option<String>,
    info_json: Option<String>,
    fetched_at: i64,
    file_count: i64,
    total_size: i64,
    stored_count: i64,
    stored_size: i64,
    active_job: Option<String>,
    last_downloaded_at: Option<i64>,
}

impl From<RepoRow> for Repo {
    fn from(r: RepoRow) -> Self {
        Repo {
            id: r.id,
            kind: RepoKind::from_str(&r.kind),
            repo_id: r.repo_id,
            upstream_id: r.upstream_id,
            revision: r.revision,
            card_data: r.card_data,
            info_json: r.info_json,
            fetched_at: r.fetched_at,
            file_count: r.file_count,
            total_size: r.total_size as u64,
            stored_count: r.stored_count,
            stored_size: r.stored_size as u64,
            active_job: r.active_job,
            last_downloaded_at: r.last_downloaded_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct FileRow2 {
    repo_id: String,
    path: String,
    size: i64,
    blob_sha: String,
    etag: Option<String>,
    is_lfs: bool,
    stored: bool,
}

#[derive(sqlx::FromRow)]
struct EventRow {
    at: i64,
    repo_id: Option<String>,
    message: String,
}

#[derive(sqlx::FromRow)]
struct JobRow {
    id: String,
    repo_id: String,
    kind: String,
    path: String,
    size: i64,
    downloaded: i64,
    status: String,
    priority: i64,
    speed_bps: f64,
    eta_secs: Option<i64>,
    error: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl From<JobRow> for Job {
    fn from(j: JobRow) -> Self {
        Job {
            id: j.id,
            repo_id: j.repo_id,
            kind: JobKind::from_str(&j.kind),
            path: j.path,
            size: if j.size > 0 { Some(j.size as u64) } else { None },
            downloaded: j.downloaded as u64,
            status: JobStatus::from_str(&j.status),
            priority: j.priority,
            speed_bps: j.speed_bps,
            eta_secs: j.eta_secs,
            error: j.error,
            created_at: j.created_at,
            updated_at: j.updated_at,
        }
    }
}

// ---------------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(id: &str, kind: RepoKind, repo_id: &str) -> Repo {
        Repo {
            id: id.into(),
            kind,
            repo_id: repo_id.into(),
            upstream_id: None,
            revision: Some("abc123".into()),
            card_data: None,
            info_json: None,
            fetched_at: 0,
            file_count: 0,
            total_size: 0,
            stored_count: 0,
            stored_size: 0,
            active_job: None,
            last_downloaded_at: None,
        }
    }

    /// list_repos aggregation (P3): in the subquery version, file/blob count and byte
    /// totals must match the old GROUP BY version; search and kind filter must work too.
    #[tokio::test]
    async fn list_repos_aggregates_files_and_blobs() {
        let dir = std::env::temp_dir().join(format!("cf-cat-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cat = Catalog::open(&dir.join("test.db")).await.unwrap();

        cat.upsert_repo(&repo("model/org/one", RepoKind::Model, "org/one")).await.unwrap();
        cat.upsert_repo(&repo("model/org/two", RepoKind::Model, "org/two")).await.unwrap();
        cat.upsert_repo(&repo("dataset/org/three", RepoKind::Dataset, "org/three")).await.unwrap();

        // org/one: 3 files, 2 of them in storage (have blob records).
        cat.ensure_blob("a".repeat(64).as_str(), 100).await.unwrap();
        cat.ensure_blob("b".repeat(64).as_str(), 200).await.unwrap();
        cat.upsert_files("model/org/one", &[
            FileRow { path: "f1".into(), size: 100, blob_sha: "a".repeat(64), etag: String::new(), is_lfs: true },
            FileRow { path: "f2".into(), size: 200, blob_sha: "b".repeat(64), etag: String::new(), is_lfs: true },
            FileRow { path: "f3".into(), size: 300, blob_sha: "c".repeat(64), etag: String::new(), is_lfs: true },
        ]).await.unwrap();
        // org/two: 1 file, not in storage.
        cat.upsert_files("model/org/two", &[
            FileRow { path: "x".into(), size: 50, blob_sha: "d".repeat(64), etag: String::new(), is_lfs: false },
        ]).await.unwrap();

        let all = cat.list_repos(None, None, 10, 0).await.unwrap();
        assert_eq!(all.len(), 3);
        let one = all.iter().find(|r| r.id == "model/org/one").unwrap();
        assert_eq!((one.file_count, one.total_size), (3, 600));
        assert_eq!((one.stored_count, one.stored_size), (2, 300));
        let two = all.iter().find(|r| r.id == "model/org/two").unwrap();
        assert_eq!((two.file_count, two.total_size), (1, 50));
        assert_eq!((two.stored_count, two.stored_size), (0, 0));

        // Kind filter + search.
        let ds = cat.list_repos(Some("dataset"), None, 10, 0).await.unwrap();
        assert_eq!(ds.len(), 1);
        assert_eq!(ds[0].id, "dataset/org/three");
        let q = cat.list_repos(None, Some("org/tw"), 10, 0).await.unwrap();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].id, "model/org/two");

        // all_extras (P3: single query): repos without extras come back with the default.
        let extras = cat.all_extras().await.unwrap();
        assert_eq!(extras.len(), 3);
        let (_, e) = extras.iter().find(|(id, _)| id == "model/org/one").unwrap();
        assert!(!e.pinned && !e.hidden && e.tags.is_empty());
        // Same semantics after set_extra: get_extra and all_extras must return the same value.
        cat.set_extra("model/org/one", &crate::model::RepoExtra {
            pinned: true,
            tags: vec!["test".into()],
            ..Default::default()
        }).await.unwrap();
        let single = cat.get_extra("model/org/one").await.unwrap();
        let extras = cat.all_extras().await.unwrap();
        let (_, e) = extras.iter().find(|(id, _)| id == "model/org/one").unwrap();
        assert_eq!((*e).pinned, single.pinned);
        assert_eq!(e.tags, single.tags);

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- catalog structure (2026-12-12): sorting, org filter, pagination, makers

    async fn open_tmp(tag: &str) -> Arc<Catalog> {
        let dir = std::env::temp_dir().join(format!("cf-cat-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Catalog::open(&dir.join("test.db")).await.unwrap()
    }

    async fn seed_repo(cat: &Catalog, id: &str, repo_id: &str, kind: RepoKind, fetched_at: i64) {
        cat.upsert_repo(&repo(id, kind, repo_id)).await.unwrap();
        sqlx::query("UPDATE repos SET fetched_at=?1 WHERE id=?2")
            .bind(fetched_at)
            .bind(id)
            .execute(cat.pool())
            .await
            .unwrap();
    }

    /// `recent` ordering: time of the most recent `done` job; falls back to fetched_at when there is none.
    #[tokio::test]
    async fn sort_recent_uses_last_done_job_then_fetched_at() {
        let cat = open_tmp("recent").await;
        seed_repo(&cat, "model/org/a", "org/a", RepoKind::Model, 100).await;
        seed_repo(&cat, "model/org/b", "org/b", RepoKind::Model, 300).await;
        seed_repo(&cat, "model/org/c", "org/c", RepoKind::Model, 200).await;
        // Done job for org/a (updated_at=500) → it becomes the most recent.
        cat.create_job(&Job {
            id: "j1".into(), repo_id: "model/org/a".into(), kind: JobKind::Model,
            path: "f".into(), size: Some(10), downloaded: 10, status: JobStatus::Done,
            priority: 0, speed_bps: 0.0, eta_secs: None, error: None, created_at: 0, updated_at: 0,
        }).await.unwrap();
        sqlx::query("UPDATE downloads SET updated_at=500 WHERE id='j1'")
            .execute(cat.pool()).await.unwrap();

        let f = RepoFilter { kind: None, q: None, org: None, sort: RepoSort::Recent, limit: 10, offset: 0 };
        let (rows, total) = cat.query_repos(&f).await.unwrap();
        assert_eq!(total, 3);
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["model/org/a", "model/org/b", "model/org/c"]);
        assert_eq!(rows[0].last_downloaded_at, Some(500)); // time of the done job
        assert_eq!(rows[2].last_downloaded_at, Some(200)); // no job → fetched_at
    }

    /// `name` ordering is by name, case-insensitive.
    #[tokio::test]
    async fn sort_name_case_insensitive() {
        let cat = open_tmp("name").await;
        seed_repo(&cat, "model/org/beta", "org/beta", RepoKind::Model, 1).await;
        seed_repo(&cat, "model/org/Alpha", "org/Alpha", RepoKind::Model, 2).await;
        seed_repo(&cat, "model/other/gamma", "other/gamma", RepoKind::Model, 3).await;

        let f = RepoFilter { kind: None, q: None, org: None, sort: RepoSort::Name, limit: 10, offset: 0 };
        let (rows, _) = cat.query_repos(&f).await.unwrap();
        let names: Vec<&str> = rows.iter().map(|r| r.repo_id.rsplit('/').next().unwrap()).collect();
        assert_eq!(names, vec!["Alpha", "beta", "gamma"]);
    }

    /// `maker` ordering is by org, on ties by name.
    #[tokio::test]
    async fn sort_maker_then_name() {
        let cat = open_tmp("maker").await;
        seed_repo(&cat, "model/zeta/a-model", "zeta/a-model", RepoKind::Model, 1).await;
        seed_repo(&cat, "model/alpha/b-model", "alpha/b-model", RepoKind::Model, 2).await;
        seed_repo(&cat, "model/zeta/zzz-model", "zeta/zzz-model", RepoKind::Model, 3).await;

        let f = RepoFilter { kind: None, q: None, org: None, sort: RepoSort::Maker, limit: 10, offset: 0 };
        let (rows, _) = cat.query_repos(&f).await.unwrap();
        let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["model/alpha/b-model", "model/zeta/a-model", "model/zeta/zzz-model"]);
    }

    /// Org filter: exact match + case-insensitive; together with the total count.
    #[tokio::test]
    async fn org_filter_exact_case_insensitive() {
        let cat = open_tmp("orgfilter").await;
        seed_repo(&cat, "model/alpha/b-model", "alpha/b-model", RepoKind::Model, 1).await;
        seed_repo(&cat, "model/alpha2/x", "alpha2/x", RepoKind::Model, 2).await; // a prefix must NOT match
        seed_repo(&cat, "model/ALPHA/y", "ALPHA/y", RepoKind::Model, 3).await;

        let f = RepoFilter { kind: None, q: None, org: Some("Alpha"), sort: RepoSort::Recent, limit: 10, offset: 0 };
        let (rows, total) = cat.query_repos(&f).await.unwrap();
        assert_eq!(total, 2);
        let mut ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, vec!["model/ALPHA/y", "model/alpha/b-model"]);
    }

    /// Pagination: total filtered count, limit/offset slices correctly.
    #[tokio::test]
    async fn pagination_totals() {
        let cat = open_tmp("page").await;
        for i in 0..5 {
            seed_repo(&cat, &format!("model/org/r{i}"), &format!("org/r{i}"), RepoKind::Model, i).await;
        }
        let f = RepoFilter { kind: None, q: None, org: None, sort: RepoSort::Recent, limit: 2, offset: 0 };
        let (rows, total) = cat.query_repos(&f).await.unwrap();
        assert_eq!(total, 5);
        assert_eq!(rows.len(), 2);
        let f2 = RepoFilter { kind: None, q: None, org: None, sort: RepoSort::Recent, limit: 2, offset: 4 };
        let (rows2, total2) = cat.query_repos(&f2).await.unwrap();
        assert_eq!(total2, 5);
        assert_eq!(rows2.len(), 1);
        // The kind-filtered total must be filtered too.
        let f3 = RepoFilter { kind: Some("dataset"), q: None, org: None, sort: RepoSort::Recent, limit: 10, offset: 0 };
        let (_, total3) = cat.query_repos(&f3).await.unwrap();
        assert_eq!(total3, 0);
    }

    /// list_makers: repo count per org + stored size + last download;
    /// sorted by count descending, on ties by name.
    #[tokio::test]
    async fn list_makers_aggregates() {
        let cat = open_tmp("makers").await;
        seed_repo(&cat, "model/google/a", "google/a", RepoKind::Model, 500).await;
        seed_repo(&cat, "model/google/b", "google/b", RepoKind::Model, 700).await;
        seed_repo(&cat, "model/unsloth/c", "unsloth/c", RepoKind::Model, 300).await;
        cat.ensure_blob("a".repeat(64).as_str(), 100).await.unwrap();
        cat.upsert_files("model/google/a", &[
            FileRow { path: "f".into(), size: 100, blob_sha: "a".repeat(64), etag: String::new(), is_lfs: true },
        ]).await.unwrap();

        let makers = cat.list_makers().await.unwrap();
        assert_eq!(makers.len(), 2);
        assert_eq!(makers[0].org, "google");
        assert_eq!(makers[0].repo_count, 2);
        assert_eq!(makers[0].stored_size, 100);
        assert_eq!(makers[0].last_downloaded_at, Some(700)); // latest fetched_at
        assert_eq!(makers[1].org, "unsloth");
        assert_eq!(makers[1].repo_count, 1);
        assert_eq!(makers[1].stored_size, 0);
        assert_eq!(makers[1].last_downloaded_at, Some(300));

        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("cf-cat-makers-{}", std::process::id())));
    }

    /// repo_variants: files grouped by version, only the versions on disk, biggest
    /// stored size first; a partly downloaded version keeps both counts.
    #[tokio::test]
    async fn repo_variants_groups_by_version() {
        let cat = open_tmp("variants").await;
        seed_repo(&cat, "model/org/m", "org/m", RepoKind::Model, 1).await;
        seed_repo(&cat, "model/org/plain", "org/plain", RepoKind::Model, 2).await;
        let sha = |c: char| c.to_string().repeat(64);
        // Blobs that exist: everything except 'c' (Q6_K), 'h' (the second Q8_0 shard)
        // and 'z' (the only file of model/org/plain).
        for c in ['a', 'b', 'd', 'e', 'f'] {
            cat.ensure_blob(&sha(c), 0).await.unwrap();
        }
        cat.upsert_files("model/org/m", &[
            FileRow { path: "m-Q4_K_M-00001-of-00002.gguf".into(), size: 10, blob_sha: sha('a'), etag: String::new(), is_lfs: true },
            FileRow { path: "m-Q4_K_M-00002-of-00002.gguf".into(), size: 10, blob_sha: sha('b'), etag: String::new(), is_lfs: true },
            FileRow { path: "m-Q6_K.gguf".into(), size: 30, blob_sha: sha('c'), etag: String::new(), is_lfs: true },
            FileRow { path: "m-Q8_0-00001-of-00002.gguf".into(), size: 25, blob_sha: sha('d'), etag: String::new(), is_lfs: true },
            FileRow { path: "m-Q8_0-00002-of-00002.gguf".into(), size: 25, blob_sha: sha('h'), etag: String::new(), is_lfs: true },
            FileRow { path: "bf16/model-00001-of-00001.safetensors".into(), size: 40, blob_sha: sha('e'), etag: String::new(), is_lfs: true },
            FileRow { path: "README.md".into(), size: 1, blob_sha: sha('f'), etag: String::new(), is_lfs: false },
        ])
        .await
        .unwrap();
        // A repo whose only file is missing → no entry in the map at all.
        cat.upsert_files("model/org/plain", &[
            FileRow { path: "m-Q4_K_M.gguf".into(), size: 10, blob_sha: sha('z'), etag: String::new(), is_lfs: true },
        ])
        .await
        .unwrap();
        let ids = vec!["model/org/m".to_string(), "model/org/plain".to_string()];
        let v = cat.repo_variants(&ids).await.unwrap();
        let m = v.get("model/org/m").expect("the repo with stored files");
        let names: Vec<&str> = m.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, vec!["bf16", "Q8_0", "Q4_K_M"]); // stored_size desc
        assert!(!v.contains_key("model/org/plain"));
        // No repos asked for: no query, empty result.
        assert!(cat.repo_variants(&[]).await.unwrap().is_empty());

        let of = |name: &str| m.iter().find(|x| x.name == name).unwrap();
        // Partial version: one of two shards on disk.
        let q8 = of("Q8_0");
        assert_eq!((q8.stored_files, q8.total_files), (1, 2));
        assert_eq!((q8.stored_size, q8.total_size), (25, 50));
        let q4 = of("Q4_K_M");
        assert_eq!((q4.stored_files, q4.total_files), (2, 2));
        assert_eq!((q4.stored_size, q4.total_size), (20, 20));
        let bf = of("bf16");
        assert_eq!((bf.stored_files, bf.total_files, bf.stored_size, bf.total_size), (1, 1, 40, 40));

        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("cf-cat-variants-{}", std::process::id())));
    }

    /// RepoSort.parse: unknown/missing value → Recent (whitelist).
    #[test]
    fn sort_parse_whitelist() {
        assert_eq!(RepoSort::parse(None), RepoSort::Recent);
        assert_eq!(RepoSort::parse(Some("recent")), RepoSort::Recent);
        assert_eq!(RepoSort::parse(Some("name")), RepoSort::Name);
        assert_eq!(RepoSort::parse(Some("maker")), RepoSort::Maker);
        assert_eq!(RepoSort::parse(Some("evil; DROP TABLE repos")), RepoSort::Recent);
        assert_eq!(RepoSort::parse(Some("")), RepoSort::Recent);
    }
}
