//! Worker pool: processes queued jobs in order.
//!
//! Job flow:
//! 1. `next_job` → (repo, path).
//! 2. Load repo meta + tree (from upstream if missing), write the file record to the catalog.
//! 3. If the blob already exists: add it to the manifest and finish the job (no download).
//! 4. Otherwise: resolve HEAD → open blob writer → segmented download → finish → manifest + DB.
//! 5. On error: the job becomes `failed` with the error message on the record;
//!    the user retries.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cf_core::catalog::Catalog;
use cf_core::model::{FileRow, Job, JobStatus, Repo, RepoKind};
use cf_storage::store::{BlobStore, ManifestEntry, RepoMeta};
use cf_upstream::client::Client;
use tokio::sync::{watch, Mutex};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::cancel;
use crate::events::{EventBus, Event};
use crate::queue::Queue;

pub struct WorkerPool {
    queue: Arc<Queue>,
    catalog: Arc<Catalog>,
    store: Arc<dyn BlobStore>,
    client: Arc<Client>,
    events: Arc<EventBus>,
    concurrency: usize,
    segments: usize,
    bandwidth: Option<u64>,
    cancel: CancellationToken,
}

impl WorkerPool {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        queue: Arc<Queue>,
        catalog: Arc<Catalog>,
        store: Arc<dyn BlobStore>,
        client: Arc<Client>,
        events: Arc<EventBus>,
        concurrency: usize,
        segments: usize,
        bandwidth: Option<u64>,
    ) -> Self {
        Self {
            queue,
            catalog,
            store,
            client,
            events,
            concurrency: concurrency.max(1),
            segments,
            bandwidth,
            cancel: CancellationToken::new(),
        }
    }

    /// Starts the worker pool; returns immediately (tasks run in the background).
    pub fn spawn(self: Arc<Self>) -> Vec<tokio::task::JoinHandle<()>> {
        (0..self.concurrency)
            .map(|i| {
                let me = self.clone();
                tokio::spawn(async move {
                    me.run(i).await;
                })
            })
            .collect()
    }

    pub fn shutdown(&self) {
        self.cancel.cancel();
    }

    async fn run(self: Arc<Self>, idx: usize) {
        loop {
            if self.cancel.is_cancelled() {
                break;
            }
            match self.queue.next_job().await {
                Ok(Some(job)) => {
                    let res = self.process(job.clone()).await;
                    match res {
                        Ok(()) => {}
                        Err(e) => {
                            error!(worker = idx, job = %job.id, "job error: {e:#}");
                            // Mark the job as failed (the user can retry).
                            let _ = self
                                .finish_job(&job, JobStatus::Failed, Some(&e.to_string()))
                                .await;
                        }
                    }
                }
                Ok(None) => {
                    // Queue empty: wait 1 s, with a cancel check.
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                        _ = self.cancel.cancelled() => break,
                    }
                }
                Err(e) => {
                    error!(worker = idx, "queue error: {e:#}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
        info!(worker = idx, "worker stopped");
    }

    async fn process(&self, job: Job) -> anyhow::Result<()> {
        let started = Instant::now();
        // Cancel (P3): token in the in-memory registry. `Queue::set_status(Cancelled)`
        // cancels it instantly; the DB state is still written as the source of truth.
        let job_token = cancel::register(&job.id);
        let _job_guard = cancel::Guard::new(job.id.clone());
        // Safety net: if the cancel arrived BEFORE the job was taken from the queue
        // and its token registered, the DB may already show it cancelled — stop
        // before starting (one read per job).
        if let Ok(Some(j)) = self.catalog.get_job(&job.id).await {
            if j.status != JobStatus::Running {
                job_token.cancel();
            }
        }
        // `job.repo_id` is the catalog id (`model/org/name`); for upstream and repo
        // paths the HF name (`org/name`) is used — mixing them writes the manifest
        // into the wrong folder.
        let repo_id = job.repo_id.clone();
        let path = job.path.clone();
        let kind = match job.kind {
            cf_core::model::JobKind::Model => RepoKind::Model,
            cf_core::model::JobKind::Dataset => RepoKind::Dataset,
        };

        // 1. Repo meta + tree.
        let repo = self.ensure_repo(&repo_id, kind).await?;
        let hf_name = repo.repo_id.clone();
        let revision = repo
            .revision
            .clone()
            .unwrap_or_else(|| "main".to_string());

        // 2. Find the file record (from the tree if missing).
        let file = match self.catalog.get_file(&repo_id, &path).await? {
            Some(f) => f,
            None => {
                self.refresh_tree(&repo_id, &hf_name, kind, &revision).await?;
                self.catalog
                    .get_file(&repo_id, &path)
                    .await?
                    .ok_or_else(|| anyhow::anyhow!("file not found: {path}"))?
            }
        };

        // 3. If the blob already exists, add it to the manifest. Even without a catalog
        // record, if it is on disk with the right size (e.g. moved manually or
        // belonging to another catalog), it is not re-downloaded. Since blobs enter
        // the store only via the atomic rename of a verified write, a size match is
        // considered sufficient; the record is added to the catalog.
        let on_disk = !file.stored
            && !file.blob_sha.is_empty()
            && matches!(self.store.blob_stat(&file.blob_sha).await, Ok(Some(n)) if n as i64 == file.size as i64);
        if on_disk {
            self.catalog.ensure_blob(&file.blob_sha, file.size as i64).await?;
            info!(path = %path, "blob already in store, download skipped");
        }
        if file.stored || on_disk {
            self.record_in_manifest(&hf_name, kind, &revision, &entry_of(&file)).await?;
            self.finish_job(&job, JobStatus::Done, None).await?;
            return Ok(());
        }

        // 4. Download.
        let (tx, mut rx) = watch::channel(0u64);
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let info = self
            .client
            .resolve_head(kind, &repo.repo_id, &revision, &path)
            .await?;
        // Blob id: for LFS the content sha256 (X-Linked-Etag on HEAD, else lfs.oid
        // from the tree); otherwise the git blob sha1 (tree oid). The Xet bridge
        // sometimes omits X-Linked-Etag — then the tree info is used and the file
        // still counts as LFS.
        let is_lfs = info.lfs_oid.is_some() || file.is_lfs;
        let blob_sha = info.lfs_oid.clone().unwrap_or_else(|| file.blob_sha.clone());
        // HF's ETag: LFS → sha256, otherwise git sha1 (without the weak `W/` prefix).
        let etag = if is_lfs { blob_sha.clone() } else { file.etag.clone().unwrap_or_else(|| blob_sha.clone()) };

        let writer = self.store.blob_begin_write(&blob_sha, info.size, true).await?;
        let writer = Arc::new(Mutex::new(Some(writer)));

        let opts = cf_upstream::download::DownloadOpts {
            segments: self.segments,
            bandwidth: self.bandwidth,
            progress: tx,
            cancel: cancel_rx,
            blob_sha: blob_sha.clone(),
            state_path: Some(self.store.blob_progress_path(&blob_sha)),
        };

        // Progress monitor: publish to DB + SSE (at most ~4/s). Cancellation now
        // comes from memory (P3): when the user cancels, `Queue::set_status` burns
        // the token instantly; the 1 s DB polling is no longer needed. DB state
        // writes continue as before.
        let catalog = self.catalog.clone();
        let events = self.events.clone();
        let job_id = job.id.clone();
        let total = info.size;
        let token = job_token.clone();
        let progress_task = tokio::spawn(async move {
            let mut last = 0u64;
            let mut last_t = Instant::now();
            let mut speed = 0.0f64;
            let mut rx_open = true;
            loop {
                tokio::select! {
                    r = rx.changed(), if rx_open => {
                        if r.is_err() { rx_open = false; continue; }
                        let now = *rx.borrow_and_update();
                        let dt = last_t.elapsed().as_secs_f64();
                        if dt >= 0.5 {
                            // Simple exponential moving average: keep the speed display from jumping.
                            let inst = now.saturating_sub(last) as f64 / dt;
                            speed = if speed == 0.0 { inst } else { speed * 0.6 + inst * 0.4 };
                            last = now;
                            last_t = Instant::now();
                        }
                        let eta = (speed > 0.0).then(|| (total.saturating_sub(now) as f64 / speed) as i64);
                        let _ = catalog.update_job_progress(&job_id, now as i64, speed, eta).await;
                        events
                            .publish(Event::Progress {
                                job_id: job_id.clone(),
                                downloaded: now,
                                total: Some(total),
                                speed,
                            })
                            .await;
                    }
                    _ = token.cancelled() => {
                        let _ = cancel_tx.send(true);
                        break;
                    }
                }
            }
        });

        let outcome = cf_upstream::download::download(
            &self.client,
            &info,
            &writer,
            &opts,
            0, // resume: a new writer always starts at 0
        )
        .await;

        progress_task.abort();
        let _ = progress_task.await;
        outcome?;

        // 5. Manifest + DB + finish.
        let entry = ManifestEntry {
            path: path.clone(),
            blob: blob_sha.clone(),
            size: info.size,
            etag: etag.clone(),
            lfs: is_lfs,
            git_oid: None,
        };
        self.catalog.ensure_blob(&blob_sha, info.size as i64).await?;
        self.catalog
            .upsert_files(
                &repo_id,
                &[FileRow {
                    path: path.clone(),
                    size: info.size,
                    blob_sha: blob_sha.clone(),
                    etag: etag.clone(),
                    is_lfs,
                }],
            )
            .await?;
        self.record_in_manifest(&hf_name, kind, &revision, &entry).await?;
        self.catalog
            .update_job_progress(&job.id, info.size as i64, 0.0, None)
            .await?;
        self.finish_job(&job, JobStatus::Done, None).await?;
        info!(path, elapsed = ?started.elapsed(), "download complete");
        Ok(())
    }

    /// Ensures the repo record exists: if missing, fetches info + tree from upstream.
    /// `repo_id`: the catalog id (`model/org/name`).
    async fn ensure_repo(&self, repo_id: &str, kind: RepoKind) -> anyhow::Result<Repo> {
        if let Some(r) = self.catalog.get_repo(repo_id).await? {
            return Ok(r);
        }
        self.refresh_repo(repo_id, kind).await?;
        self.catalog
            .get_repo(repo_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("repo could not be saved: {repo_id}"))
    }

    /// Fetches repo info + tree from upstream and writes them to the catalog + store.
    async fn refresh_repo(&self, repo_id: &str, kind: RepoKind) -> anyhow::Result<()> {
        let hf_name = repo_id
            .strip_prefix(&format!("{}/", kind.as_str()))
            .unwrap_or(repo_id)
            .to_string();
        let info = self.client.repo_info(kind, &hf_name).await?;
        let sha = info
            .get("sha")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| "main".to_string());
        let card_data = info.get("cardData").cloned();
        let last_modified = info
            .get("lastModified")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        let repo = Repo {
            id: repo_id.to_string(),
            kind,
            repo_id: hf_name.clone(),
            upstream_id: info.get("id").and_then(|v| v.as_str()).map(str::to_string),
            revision: Some(sha.clone()),
            card_data: card_data.clone().map(|v| v.to_string()),
            info_json: Some(info.to_string()),
            fetched_at: chrono::Utc::now().timestamp(),
            file_count: 0,
            total_size: 0,
            stored_count: 0,
            stored_size: 0,
            active_job: None,
            last_downloaded_at: None,
        };
        self.catalog.upsert_repo(&repo).await?;

        // Meta + tree into the store.
        let meta = RepoMeta {
            kind: kind.as_str().to_string(),
            repo_id: hf_name.clone(),
            info: info.clone(),
            card_data: card_data.unwrap_or_else(|| serde_json::Value::Null),
            revision: Some(sha.clone()),
            last_modified,
        };
        self.store.put_repo_meta(kind.as_str(), &hf_name, &meta).await?;

        self.refresh_tree(repo_id, &hf_name, kind, &sha).await?;
        Ok(())
    }

    /// Fetches the tree and writes it to the catalog. Does NOT touch the manifest:
    /// the manifest lists only files actually present in the store (clients request
    /// every file listed there). Also does not write to the `blobs` table — that
    /// table means "blob exists on disk".
    async fn refresh_tree(&self, repo_id: &str, hf_name: &str, kind: RepoKind, revision: &str) -> anyhow::Result<()> {
        let files = self.client.tree(kind, hf_name, revision, true).await?;
        let rows: Vec<FileRow> = files
            .iter()
            .map(|f| FileRow {
                path: f.path.clone(),
                size: f.size,
                blob_sha: f.blob_sha.clone(),
                etag: f.etag.clone(),
                is_lfs: f.is_lfs,
            })
            .collect();
        self.catalog.upsert_files(repo_id, &rows).await?;
        Ok(())
    }

    /// Adds the downloaded (or already present) file to the snapshot manifest.
    /// `hf_name`: `org/name` (repo path).
    ///
    /// The lock now lives in the store (P4): `update_manifest` locks per
    /// (kind, repo, rev) key — jobs finishing concurrently from the same repo
    /// queue up, while DIFFERENT repos never wait on each other (old behaviour:
    /// one global lock). Reads are cached (P2).
    async fn record_in_manifest(
        &self,
        hf_name: &str,
        kind: RepoKind,
        revision: &str,
        entry: &ManifestEntry,
    ) -> anyhow::Result<()> {
        let e = entry.clone();
        self.store
            .update_manifest(kind.as_str(), hf_name, revision, &mut move |m| {
                m.entries.insert(e.path.clone(), e.clone());
                true
            })
            .await?;
        Ok(())
    }

    /// Finishes the job — only if it is still `running` (a user's cancel is not
    /// overwritten).
    async fn finish_job(&self, job: &Job, status: JobStatus, error: Option<&str>) -> anyhow::Result<()> {
        if !self
            .catalog
            .transition_job(&job.id, &["running"], status.as_str(), error)
            .await?
        {
            return Ok(());
        }
        let mut j = job.clone();
        j.status = status;
        j.error = error.map(str::to_string);
        self.events.publish_status(&j).await;
        Ok(())
    }
}

fn entry_of(f: &cf_core::model::File) -> ManifestEntry {
    ManifestEntry {
        path: f.path.clone(),
        blob: f.blob_sha.clone(),
        size: f.size,
        etag: f.etag.clone().unwrap_or_else(|| f.blob_sha.clone()),
        lfs: f.is_lfs,
        git_oid: None,
    }
}