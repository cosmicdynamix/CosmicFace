//! Progress event broadcast (for SSE).
//!
//! Event types: `job_status` (job state changed), `progress` (bytes progressed),
//! `queue` (queue changed), `log` (info message). Each subscriber receives every
//! event on its own channel; a slow subscriber never loses events (the oldest is
//! dropped when the channel fills up).

use std::sync::Arc;

use cf_core::catalog::Catalog;
use cf_core::model::Job;
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub enum Event {
    JobStatus(Job),
    Progress { job_id: String, downloaded: u64, total: Option<u64>, speed: f64 },
    Queue { repo_id: Option<String>, message: String },
    Log { message: String },
}

impl Event {
    pub fn to_json(&self) -> String {
        match self {
            Event::JobStatus(j) => {
                serde_json::to_string(&serde_json::json!({
                    "type": "job_status",
                    "job": j,
                }))
                .unwrap_or_default()
            }
            Event::Progress { job_id, downloaded, total, speed } => {
                serde_json::to_string(&serde_json::json!({
                    "type": "progress",
                    "job_id": job_id,
                    "downloaded": downloaded,
                    "total": total,
                    "speed": speed,
                }))
                .unwrap_or_default()
            }
            Event::Queue { repo_id, message } => {
                serde_json::to_string(&serde_json::json!({
                    "type": "queue",
                    "repo_id": repo_id,
                    "message": message,
                }))
                .unwrap_or_default()
            }
            Event::Log { message } => {
                serde_json::to_string(&serde_json::json!({
                    "type": "log",
                    "message": message,
                }))
                .unwrap_or_default()
            }
        }
    }
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<Arc<Event>>,
    catalog: Arc<Catalog>,
}

impl EventBus {
    pub fn new(catalog: Arc<Catalog>) -> Self {
        let (tx, _) = broadcast::channel(256);
        Self { tx, catalog }
    }

    /// A new subscriber (SSE connection).
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Event>> {
        self.tx.subscribe()
    }

    pub async fn publish(&self, ev: Event) {
        // Silently ignore when there are no subscribers.
        let _ = self.tx.send(Arc::new(ev));
    }

    pub async fn publish_status(&self, job: &Job) {
        let _ = self.catalog.push_event(Some(&job.repo_id), &format!("{}: {}", job.path, job.status.as_str())).await;
        let _ = self.publish(Event::JobStatus(job.clone())).await;
    }

    pub async fn publish_queue(&self, repo_id: &str, message: &str) {
        let _ = self.catalog.push_event(Some(repo_id), message).await;
        let _ = self
            .publish(Event::Queue {
                repo_id: Some(repo_id.to_string()),
                message: message.to_string(),
            })
            .await;
    }

    pub async fn publish_log(&self, message: &str) {
        let _ = self.catalog.push_event(None, message).await;
        let _ = self.publish(Event::Log { message: message.to_string() }).await;
    }
}