//! In-memory job cancellation registry (P3).
//!
//! Why: workers used to poll the DB once per second for job state ("did the user
//! cancel?"). The cancel signal now comes from memory: `Queue::set_status(Cancelled)`
//! cancels the job's token immediately and wakes the worker's progress-monitoring
//! task without waiting. The DB state remains the source of truth (still written
//! as before); the registry is only the fast path.
//!
//! One registry per process: `Queue` and `WorkerPool` are constructed separately
//! (a shared Arc cannot be passed due to a main.rs workaround), and since job
//! ids (uuid) are unique, the key is sufficient.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use tokio_util::sync::CancellationToken;

fn registry() -> &'static Mutex<HashMap<String, CancellationToken>> {
    static REG: OnceLock<Mutex<HashMap<String, CancellationToken>>> = OnceLock::new();
    REG.get_or_init(Default::default)
}

/// Creates a token for the job and adds it to the registry; the worker holds the
/// token for the duration of the job.
pub fn register(job_id: &str) -> CancellationToken {
    let t = CancellationToken::new();
    if let Ok(mut m) = registry().lock() {
        m.insert(job_id.to_string(), t.clone());
    }
    t
}

/// Cancels the job's token (true if it was registered). If there is no worker it
/// is a silent no-op: the state in the DB is already recorded, and the job may
/// never have entered the queue.
pub fn cancel(job_id: &str) -> bool {
    registry()
        .lock()
        .map(|m| m.get(job_id).is_some_and(|t| { t.cancel(); true }))
        .unwrap_or(false)
}

/// RAII guard that removes the token from the registry when the job finishes.
pub struct Guard(String);

impl Guard {
    pub fn new(job_id: impl Into<String>) -> Self {
        Self(job_id.into())
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Ok(mut m) = registry().lock() {
            m.remove(&self.0);
        }
    }
}