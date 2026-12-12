//! In-memory manifest cache + per-(repo, revision) write lock (P2/P4).
//!
//! Why: every blob request read and parsed the `snapshots/<rev>/manifest.json` file
//! from disk; on a CIFS mount that meant a network round trip per file. Manifests
//! are small (a few to a few hundred entries), so they are kept in memory. EVERY write
//! in this process also updates the cache; thus reads never see stale data within the process.
//!
//! The lock is per key: read-modify-write operations on the same manifest are queued,
//! different repos/revisions don't wait for each other (old behaviour: a single global lock).
//!
//! Note: manifests are assumed to change in this process only, via `LocalStore`.
//! An external change on disk (manual edit, another instance) is not seen until
//! restart — a single server process is valid for this deployment.

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::store::Manifest;

/// Cache/lock key: (store type, repo, revision).
type Key = (String, String, String);

#[derive(Default)]
pub struct ManifestCache {
    /// Cached manifests (an entry is inserted only AFTER the write succeeds on disk).
    entries: Mutex<HashMap<Key, Arc<Manifest>>>,
    /// Per-key write locks: created on first use, then shared.
    locks: Mutex<HashMap<Key, Arc<Mutex<()>>>>,
}

impl ManifestCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(kind: &str, repo: &str, rev: &str) -> Key {
        (kind.to_string(), repo.to_string(), rev.to_string())
    }

    /// The manifest from the cache (a copy). `None` if absent — reading from disk is the caller's job.
    pub async fn get(&self, kind: &str, repo: &str, rev: &str) -> Option<Manifest> {
        self.entries
            .lock()
            .await
            .get(&Self::key(kind, repo, rev))
            .map(|m| m.as_ref().clone())
    }

    /// Writes the manifest into the cache (called after the disk write succeeds).
    pub async fn put(&self, kind: &str, repo: &str, rev: &str, m: &Manifest) {
        self.entries
            .lock()
            .await
            .insert(Self::key(kind, repo, rev), Arc::new(m.clone()));
    }

    /// Drops all cache entries for a repo (after `delete_repo`).
    pub async fn remove_repo(&self, kind: &str, repo: &str) {
        self.entries.lock().await.retain(|(k, r, _), _| !(k == kind && r == repo));
    }

    /// Returns the per-key write lock. Usage:
    /// ```ignore
    /// let lk = cache.lock(kind, repo, rev).await;
    /// let _g = lk.lock().await; // guard, valid while lk (Arc) is in scope
    /// ```
    /// Read-modify-write operations on the same (kind, repo, rev) are serialized;
    /// different keys proceed in parallel. Because the lock object is shared via Arc,
    /// it is fine if the map entry is never removed (the key count is bounded by
    /// repo×revision and small).
    pub async fn lock(&self, kind: &str, repo: &str, rev: &str) -> Arc<Mutex<()>> {
        let k = Self::key(kind, repo, rev);
        let mut locks = self.locks.lock().await;
        locks.entry(k).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    }
}