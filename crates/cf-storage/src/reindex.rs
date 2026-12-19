//! Rebuilds the SQLite catalog from the manifest/meta JSON files in the store (`cosmicface reindex`).
//!
//! Scenario: the DB was deleted/corrupted, or the store was moved from another machine.
//! For every repo and every revision in the store, the manifest is read and the `files`
//! table is filled; blob sizes go to `blobs`, meta to `repos`. Blobs that exist in the
//! store but are absent from the DB (partial cleanup) are ignored.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use cf_core::catalog::Catalog;
use cf_core::model::{FileRow, Repo, RepoKind};
use tracing::info;

use crate::store::*;

pub async fn reindex(catalog: &Arc<Catalog>, store: &dyn BlobStore) -> anyhow::Result<ReindexReport> {
    let mut report = ReindexReport::default();
    let repos_dir = store.root().join("repos");
    let mut seen: HashSet<String> = HashSet::new();

    for kind in ["model", "dataset"] {
        // Layout: repos/<kind>/<org>/<name>/snapshots/<rev>/manifest.json
        for org in list_dirs(&repos_dir.join(kind)).await? {
            for name in list_dirs(&repos_dir.join(kind).join(&org)).await? {
                let repo_id = format!("{org}/{name}");
                if !cf_core::util::valid_repo(&repo_id) {
                    continue;
                }
                let id = format!("{kind}/{repo_id}");
                match index_repo(catalog, store, kind, &repo_id, &id).await? {
                    Some(r) => {
                        seen.insert(id);
                        report.repos += 1;
                        report.revisions += r.revisions;
                        report.files += r.files;
                        report.bytes += r.bytes;
                    }
                    None => report.skipped += 1,
                }
            }
        }
    }

    // Drop catalog rows that no longer match a repo on disk (e.g. rows written by an
    // older, buggy reindex such as `model/openai`). Repos with an active job are kept.
    for r in catalog.list_repos(None, None, i64::MAX, 0).await? {
        if !seen.contains(&r.id) && r.active_job.is_none() && catalog.delete_repo(&r.id).await? {
            report.removed += 1;
        }
    }

    info!(
        repos = report.repos,
        files = report.files,
        skipped = report.skipped,
        removed = report.removed,
        "reindex complete"
    );
    Ok(report)
}

struct RepoIndex {
    revisions: u64,
    files: u64,
    bytes: u64,
}

/// Indexes one repo. Returns `None` (and writes nothing) when none of its blobs is
/// on disk: leftovers of cancelled/deleted downloads are not resurrected.
async fn index_repo(
    catalog: &Arc<Catalog>,
    store: &dyn BlobStore,
    kind: &str,
    repo_id: &str,
    id: &str,
) -> anyhow::Result<Option<RepoIndex>> {
    let meta = store.repo_meta(kind, repo_id).await?;
    let (info_json, card_data, mut revision) = match &meta {
        Some(m) => (Some(m.info.to_string()), Some(m.card_data.to_string()), m.revision.clone()),
        None => (None, None, None),
    };

    // Read every snapshot manifest; remember its modification time.
    let mut manifests: Vec<(String, std::time::SystemTime, Manifest)> = Vec::new();
    let snaps = store.repo_dir(kind, repo_id).join("snapshots");
    for rev in list_dirs(&snaps).await? {
        let mf = snaps.join(&rev).join("manifest.json");
        let Ok(text) = tokio::fs::read_to_string(&mf).await else { continue };
        let Ok(m) = serde_json::from_str::<Manifest>(&text) else { continue };
        let mtime = tokio::fs::metadata(&mf)
            .await
            .and_then(|md| md.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        manifests.push((rev, mtime, m));
    }
    if manifests.is_empty() {
        return Ok(None);
    }

    // The `files` table describes ONE revision: the one recorded in meta if its
    // snapshot exists, otherwise the most recently written snapshot.
    let active = revision
        .as_deref()
        .and_then(|r| manifests.iter().position(|(rev, _, _)| rev == r))
        .unwrap_or_else(|| {
            manifests
                .iter()
                .enumerate()
                .max_by_key(|(_, (_, t, _))| *t)
                .map(|(i, _)| i)
                .unwrap_or(0)
        });
    let (active_rev, _, manifest) = &manifests[active];
    if revision.is_none() {
        revision = Some(active_rev.clone());
    }

    let mut files: Vec<FileRow> = Vec::new();
    let mut total = 0u64;
    let mut present: Vec<(String, u64)> = Vec::new();
    // Download date: the newest modification time among the blobs on disk. Without
    // this, `upsert_repo` would stamp every repo with the reindex time.
    let mut newest: Option<std::time::SystemTime> = None;
    for e in manifest.entries.values() {
        files.push(FileRow {
            path: e.path.clone(),
            size: e.size,
            blob_sha: e.blob.clone(),
            etag: e.etag.clone(),
            is_lfs: e.lfs,
        });
        total += e.size;
        // `blobs` = "present on disk": only blobs actually found with the matching size.
        if store.blob_stat(&e.blob).await?.is_some_and(|n| n == e.size) {
            if valid_blob_id(&e.blob) {
                if let Ok(md) = tokio::fs::metadata(blob_path(store.root(), &e.blob)).await {
                    if let Ok(m) = md.modified() {
                        newest = Some(m).max(newest);
                    }
                }
            }
            present.push((e.blob.clone(), e.size));
        }
    }
    if present.is_empty() {
        return Ok(None);
    }
    for (sha, size) in &present {
        catalog.ensure_blob(sha, *size as i64).await?;
    }

    catalog
        .upsert_repo(&Repo {
            id: id.to_string(),
            kind: RepoKind::from_str(kind),
            repo_id: repo_id.to_string(),
            upstream_id: None,
            revision,
            card_data,
            info_json,
            fetched_at: 0,
            file_count: files.len() as i64,
            total_size: total,
            stored_count: 0,
            stored_size: 0,
            active_job: None,
            last_downloaded_at: None,
        })
        .await?;
    // Replace the reindex-time `fetched_at` with the real download date (blob mtime).
    // A done job still wins over it in `last_downloaded_at` (COALESCE in list_repos).
    if let Some(t) = newest {
        if let Ok(d) = t.duration_since(std::time::UNIX_EPOCH) {
            catalog.set_fetched_at(id, d.as_secs() as i64).await?;
        }
    }
    catalog.upsert_files(id, &files).await?;
    Ok(Some(RepoIndex { revisions: manifests.len() as u64, files: files.len() as u64, bytes: total }))
}

/// Names of the sub-directories of `dir` (empty if it does not exist), sorted.
async fn list_dirs(dir: &Path) -> anyhow::Result<Vec<String>> {
    let mut out = Vec::new();
    let mut rd = match tokio::fs::read_dir(dir).await {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e.into()),
    };
    while let Some(ent) = rd.next_entry().await? {
        if ent.file_type().await?.is_dir() {
            let name = ent.file_name().to_string_lossy().to_string();
            if !name.starts_with('.') && !name.starts_with('@') {
                out.push(name);
            }
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::LocalStore;

    /// reindex must stamp the download date from the blob mtimes on disk, not with
    /// the reindex time: `last_downloaded_at` == the newest present blob's mtime.
    #[tokio::test]
    async fn reindex_sets_last_downloaded_from_blob_mtime() {
        let dir = std::env::temp_dir().join(format!("cf-reindex-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = LocalStore::new(&dir);
        store.init().await.unwrap();
        let cat = Catalog::open(&dir.join("test.db")).await.unwrap();

        // One blob in the store...
        let data = b"cosmicface reindex test".to_vec();
        let sha = { let mut h = Sha256::new(); h.update(&data); h.hex() };
        let size = data.len() as u64;
        let mut w = store.blob_begin_write(&sha, size, false).await.unwrap();
        w.write_at(0, &data).await.unwrap();
        w.finish(&sha, size).await.unwrap();

        // ...and a manifest referencing it (no repo meta: reindex tolerates that).
        let entry = ManifestEntry {
            path: "a.bin".into(), blob: sha.clone(), size, etag: "e".into(), lfs: true, git_oid: None,
        };
        let mut m = Manifest { revision: "rev1".into(), entries: Default::default() };
        m.entries.insert(entry.path.clone(), entry);
        store.put_manifest("model", "org/repo", "rev1", &m).await.unwrap();

        // Old, fixed mtime: unix 1631536000 (2021-09-13T12:26:40Z).
        const OLD: i64 = 1_631_536_000;
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(OLD as u64);
        std::fs::File::open(blob_path(store.root(), &sha)).unwrap().set_modified(old).unwrap();

        reindex(&cat, &store).await.unwrap();

        let repos = cat.list_repos(None, None, 10, 0).await.unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].id, "model/org/repo");
        assert_eq!(repos[0].last_downloaded_at, Some(OLD));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[derive(Default, Debug)]
pub struct ReindexReport {
    pub repos: u64,
    /// Repo folders on disk with no stored blob (not indexed).
    pub skipped: u64,
    /// Stale catalog rows removed (no matching repo on disk).
    pub removed: u64,
    pub revisions: u64,
    pub files: u64,
    pub bytes: u64,
}
