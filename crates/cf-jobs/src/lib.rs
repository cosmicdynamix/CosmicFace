//! Download jobs: queue (persistent in SQLite), worker pool, progress broadcasts (SSE).

pub mod queue;
pub mod worker;
pub mod events;
pub mod cancel;

pub use queue::Queue;
pub use worker::WorkerPool;
pub use events::EventBus;