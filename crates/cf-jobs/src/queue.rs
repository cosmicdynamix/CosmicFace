//! Persistent job queue (SQLite-based).
//!
//! - `enqueue`: does not add a duplicate if a pending job exists for (repo, path).
//! - `next`: atomically moves the first `queued` job from the queue to `running`.
//! - Jobs live in the `downloads` table; after a crash, `recover` moves `running`
//!   back to `queued`.

use std::sync::Arc;

use cf_core::catalog::Catalog;
use cf_core::model::{Job, JobKind, JobStatus, RepoKind};
use uuid::Uuid;

use crate::events::EventBus;

pub struct Queue {
    catalog: Arc<Catalog>,
    events: Arc<EventBus>,
}

impl Queue {
    pub fn new(catalog: Arc<Catalog>, events: Arc<EventBus>) -> Self {
        Self { catalog, events }
    }

    /// Adds a new job to the queue. If an active job already exists for the same
    /// (repo, path), it is returned instead.
    /// Returns: (job, is_new). If two concurrent inserts hit the unique index,
    /// the winning job is returned.
    pub async fn enqueue(
        &self,
        repo_id: &str,
        kind: RepoKind,
        path: &str,
        size: Option<u64>,
    ) -> anyhow::Result<(Job, bool)> {
        if let Some(j) = self.catalog.find_active_job(repo_id, path).await? {
            return Ok((j, false));
        }
        let job = Job {
            id: Uuid::new_v4().to_string(),
            repo_id: repo_id.to_string(),
            kind: match kind {
                RepoKind::Model => JobKind::Model,
                RepoKind::Dataset => JobKind::Dataset,
            },
            path: path.to_string(),
            size,
            downloaded: 0,
            status: JobStatus::Queued,
            priority: 0,
            speed_bps: 0.0,
            eta_secs: None,
            error: None,
            created_at: chrono::Utc::now().timestamp(),
            updated_at: chrono::Utc::now().timestamp(),
        };
        if let Err(e) = self.catalog.create_job(&job).await {
            if let Some(j) = self.catalog.find_active_job(repo_id, path).await? {
                return Ok((j, false));
            }
            return Err(e);
        }
        self.events
            .publish_queue(repo_id, &format!("added to queue: {path}"))
            .await;
        tracing::info!(repo = repo_id, path, "job added to queue");
        Ok((job, true))
    }

    /// Takes one job from the queue (queued → running). None if empty.
    pub async fn next_job(&self) -> anyhow::Result<Option<Job>> {
        let row = sqlx::query_as::<_, JobRow>(
            "SELECT id FROM downloads WHERE status = 'queued'
             ORDER BY priority DESC, created_at ASC LIMIT 1",
        )
        .fetch_optional(self.catalog.pool())
        .await?;
        let Some(id) = row else { return Ok(None) };
        let res = sqlx::query(
            "UPDATE downloads SET status = 'running', updated_at = strftime('%s','now')
             WHERE id = ?1 AND status = 'queued'",
        )
        .bind(&id.id)
        .execute(self.catalog.pool())
        .await?;
        if res.rows_affected() == 0 {
            return Ok(None); // another worker took it
        }
        Ok(self.catalog.get_job(&id.id).await?)
    }

    /// After a crash: running → queued.
    pub async fn recover(&self) -> anyhow::Result<u64> {
        let n = self.catalog.recover_running_jobs().await?;
        if n > 0 {
            tracing::info!(n, "unfinished jobs returned to queue");
        }
        Ok(n)
    }

    /// Updates a job's state (from outside the worker: pause/cancel/resume).
    /// User-initiated state changes (cancel, etc.) apply to active jobs only —
    /// a finished (`done`) job is not corrupted by a cancel. A running download
    /// is stopped instantly thanks to the in-memory cancel token (P3).
    pub async fn set_status(&self, job_id: &str, status: JobStatus, error: Option<&str>) -> anyhow::Result<()> {
        self.catalog
            .transition_job(job_id, &["queued", "running", "paused"], status.as_str(), error)
            .await?;
        // User cancel (P3): stop the running worker INSTANTLY via the in-memory token.
        // The DB state was already written above (source of truth); the token is
        // only the fast path.
        if matches!(status, JobStatus::Cancelled) {
            crate::cancel::cancel(job_id);
        }
        if let Some(j) = self.catalog.get_job(job_id).await? {
            self.events
                .publish_status(&j)
                .await;
        }
        Ok(())
    }

    /// Requeues a failed/cancelled job on the SAME record.
    /// Previously "retry" opened a new job; because the old row stayed `failed`
    /// and the button kept showing, repeated clicks piled up duplicate jobs.
    /// If an active job already exists for the same file, nothing is done (false).
    pub async fn requeue(&self, job_id: &str) -> anyhow::Result<bool> {
        let Some(j) = self.catalog.get_job(job_id).await? else {
            return Ok(false);
        };
        if self.catalog.find_active_job(&j.repo_id, &j.path).await?.is_some() {
            return Ok(false);
        }
        let moved = self
            .catalog
            .transition_job(job_id, &["failed", "cancelled"], JobStatus::Queued.as_str(), None)
            .await?;
        if moved {
            if let Some(j) = self.catalog.get_job(job_id).await? {
                self.events.publish_status(&j).await;
            }
            tracing::info!(repo = %j.repo_id, path = %j.path, "job requeued");
        }
        Ok(moved)
    }

    pub async fn list(&self, limit: i64) -> anyhow::Result<Vec<Job>> {
        self.catalog.list_jobs(limit).await
    }
}

#[derive(sqlx::FromRow)]
struct JobRow {
    id: String,
}