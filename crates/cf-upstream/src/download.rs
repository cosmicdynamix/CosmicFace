//! File download: segmented parallel download + Range resume + sha256 verification.
//!
//! Flow:
//! 1. Resolve the meta with HEAD (size, ETag, LFS sha256, commit).
//! 2. Write to the target `cf-storage::BlobWriter`; error if the ETag changed (the caller restarts from scratch).
//! 3. Up to `segments` concurrent connections; each fetches its own range,
//!    with the bandwidth limit and a cancel signal.
//! 4. Writer `finish`: verifies size + sha256, moves atomically.
//!
//! ETag note: on HF Xet/CFS repos, ETag = `X-Linked-ETag` (content sha256).
//! This value is exactly the blob sha256 (verified with resolve HEAD).

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use futures::StreamExt;
use cf_storage::store::BlobWriter;
use tokio::sync::{watch, Mutex};
use tracing::debug;

use crate::client::{Client, ResolveInfo};

/// Download options.
#[derive(Debug, Clone)]
pub struct DownloadOpts {
    /// Number of concurrent segments.
    pub segments: usize,
    /// Bandwidth limit (bytes/s); None = unlimited.
    pub bandwidth: Option<u64>,
    /// Progress feedback (total bytes).
    pub progress: watch::Sender<u64>,
    /// Cancel signal.
    pub cancel: watch::Receiver<bool>,
    /// Blob sha256 (the caller knows it: LFS oid or from the tree).
    pub blob_sha: String,
    /// Partial download progress file (for resuming on restart). None = no resume.
    pub state_path: Option<std::path::PathBuf>,
}

/// Progress stored on disk: bytes written per segment.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct ProgressFile {
    size: u64,
    etag: String,
    segments: Vec<SegmentProgress>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct SegmentProgress {
    start: u64,
    end: u64,
    written: u64,
}

/// Loads the saved progress; returns empty if size/ETag don't match (download from scratch).
async fn load_progress(
    path: &std::path::Path,
    size: u64,
    etag: &str,
    ranges: &[(u64, u64)],
) -> Vec<u64> {
    let mut written = vec![0u64; ranges.len()];
    let Ok(text) = tokio::fs::read_to_string(path).await else { return written };
    let Ok(pf) = serde_json::from_str::<ProgressFile>(&text) else { return written };
    if pf.size != size || norm_etag(&pf.etag) != norm_etag(etag) {
        return written;
    }
    for (i, (s, e)) in ranges.iter().enumerate() {
        if let Some(sp) = pf.segments.iter().find(|sp| sp.start == *s && sp.end == *e) {
            // Written bytes can never exceed the segment boundary (corrupt-file protection).
            written[i] = sp.written.min(e - s + 1);
        }
    }
    written
}

async fn save_progress(path: &std::path::Path, pf: &ProgressFile) {
    let Ok(json) = serde_json::to_vec(pf) else { return };
    let tmp = path.with_extension("json.tmp");
    if tokio::fs::write(&tmp, &json).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, path).await;
    }
}

/// Download result.
#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub blob_sha: String,
    pub size: u64,
    pub etag: String,
    pub commit: Option<String>,
    pub bytes: u64,
    pub elapsed: Duration,
}

/// Shared state for a concurrent segment.
struct SegmentState {
    downloaded: AtomicU64,
    /// Bytes persisted to disk (from the start of this segment) — for resuming.
    flushed: AtomicU64,
    /// 0 = running, 1 = done, 2 = error.
    state: AtomicU8,
}

/// Downloads a single file. `writer` must be opened for the target sha, and the `resume_from` bytes already written.
pub async fn download(
    client: &Client,
    info: &ResolveInfo,
    writer: &Arc<Mutex<Option<Box<dyn BlobWriter>>>>,
    opts: &DownloadOpts,
    resume_from: u64,
) -> Result<DownloadOutcome> {
    let start = Instant::now();
    let size = info.size;
    if size == 0 {
        return Err(anyhow!("cannot download an empty file: {}", info.url));
    }
    let blob_sha = opts.blob_sha.clone();

    let initial = resume_from.min(size);
    opts.progress.send_replace(initial);

    // Already complete?
    if initial >= size {
        let mut w = writer.lock().await;
        if let Some(boxed) = std::mem::replace(&mut *w, None) {
            let r = boxed.finish(&blob_sha, size).await?;
            drop(r);
        }
        return Ok(DownloadOutcome {
            blob_sha,
            size,
            etag: info.etag.clone(),
            commit: info.commit.clone(),
            bytes: initial,
            elapsed: start.elapsed(),
        });
    }

    // Segment ranges: [initial, size) split evenly.
    // `end` is kept INCLUSIVE: the HTTP Range "bytes=start-end" form is inclusive
    // (bytes=0-105404423 → 105404424 bytes). get_stream writes this value directly into the header.
    let segs = opts.segments.clamp(1, 16);
    let total = size - initial;
    let chunk = total / segs as u64;
    let mut ranges: Vec<(u64, u64)> = Vec::with_capacity(segs);
    let mut acc = initial;
    for i in 0..segs {
        // inclusive end: last segment size-1, others acc+chunk-1
        let end_incl = if i == segs - 1 { size - 1 } else { acc + chunk - 1 };
        if acc <= end_incl {
            ranges.push((acc, end_incl));
        }
        acc = end_incl + 1;
    }

    // Resume: segment progress saved on disk (restart / failed attempt).
    let written: Vec<u64> = match &opts.state_path {
        Some(p) => load_progress(p, size, &info.etag, &ranges).await,
        None => vec![0u64; ranges.len()],
    };
    let resumed: u64 = written.iter().sum();
    if resumed > 0 {
        tracing::info!(bytes = resumed, "resuming download from where it left off");
    }
    opts.progress.send_replace(initial + resumed);
    let ranges: Arc<Vec<(u64, u64)>> = Arc::new(ranges);
    let written: Arc<Vec<u64>> = Arc::new(written);

    let states: Vec<Arc<SegmentState>> = ranges
        .iter()
        .enumerate()
        .map(|(i, _)| {
            Arc::new(SegmentState {
                downloaded: AtomicU64::new(written[i]),
                flushed: AtomicU64::new(written[i]),
                state: AtomicU8::new(0),
            })
        })
        .collect();

    // Progress aggregator: publish the total every 250 ms.
    let prog_tx = opts.progress.clone();
    let states_for_prog = states.clone();
    let cancel_for_prog = opts.cancel.clone();
    let ranges_for_prog = ranges.clone();
    let state_path = opts.state_path.clone();
    let etag_for_prog = info.etag.clone();
    let prog_task = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(250));
        let mut saves = 0u32;
        loop {
            ticker.tick().await;
            if *cancel_for_prog.borrow() {
                break;
            }
            let sum: u64 = states_for_prog
                .iter()
                .map(|s| s.downloaded.load(Ordering::Relaxed))
                .sum();
            prog_tx.send_replace(initial + sum);
            // Write progress to disk every ~2 s (for resuming after a crash/restart).
            saves += 1;
            if let Some(path) = &state_path {
                if saves % 8 == 0 {
                    let pf = ProgressFile {
                        size,
                        etag: etag_for_prog.clone(),
                        segments: ranges_for_prog
                            .iter()
                            .enumerate()
                            .map(|(i, (s, e))| SegmentProgress {
                                start: *s,
                                end: *e,
                                written: states_for_prog[i].flushed.load(Ordering::Relaxed),
                            })
                            .collect(),
                    };
                    save_progress(path, &pf).await;
                }
            }
            if states_for_prog.iter().all(|s| s.state.load(Ordering::Relaxed) != 0) {
                break;
            }
        }
    });

    // Segment tasks.
    let mut tasks = Vec::with_capacity(ranges.len());
    for (i, (s, e)) in ranges.iter().enumerate() {
        let client = client.clone();
        let url = info.url.clone();
        let state = states[i].clone();
        let writer = writer.clone();
        let cancel = opts.cancel.clone();
        let bandwidth = opts.bandwidth;
        let etag = info.etag.clone();
        // Skip the bytes already written for this segment.
        let (s, e) = (*s + written[i], *e);
        tasks.push(tokio::spawn(async move {
            // The segment may be fully written due to resume: skip the request.
            let res = if s > e {
                Ok(())
            } else {
                fetch_segment(&client, &url, s, e, &writer, &state, &cancel, bandwidth, &etag).await
            };
            match res {
                Ok(()) => {
                    state.state.store(1, Ordering::Relaxed);
                    Ok(())
                }
                Err(err) => {
                    state.state.store(2, Ordering::Relaxed);
                    Err(err)
                }
            }
        }));
    }

    // Collect results.
    let mut first_err: Option<anyhow::Error> = None;
    for t in tasks {
        match t.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(anyhow!("segment task panicked: {e}"));
                }
            }
        }
    }
    prog_task.abort();

    if let Some(e) = first_err {
        if *opts.cancel.borrow() {
            return Err(anyhow!("cancelled"));
        }
        return Err(e);
    }

    // Finish: verify + move.
    {
        let mut w = writer.lock().await;
        let writer_opt = std::mem::replace(&mut *w, None);
        if let Some(boxed) = writer_opt {
            let r = boxed.finish(&blob_sha, size).await?;
            drop(r);
        }
    }

    Ok(DownloadOutcome {
        blob_sha,
        size,
        etag: info.etag.clone(),
        commit: info.commit.clone(),
        bytes: size,
        elapsed: start.elapsed(),
    })
}

/// ETag normalization: the `W/` weak prefix and surrounding quotes are removed.
fn norm_etag(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix("W/").unwrap_or(t);
    t.trim_matches('"').to_string()
}

/// Segment failure classification.
enum SegFailure {
    /// Connection drop / timeout / missing data: retry with resume.
    Transient(anyhow::Error),
    /// ETag change / cancel / disk error: fail the job.
    Fatal(anyhow::Error),
}

/// Fetches a single segment: Range GET, writes the stream to the writer, preserves ETag consistency.
/// On transient errors (connection drop, timeout) it retries from the current position with
/// resume and backoff; after 8 attempts the job fails.
async fn fetch_segment(
    client: &Client,
    url: &str,
    start: u64,
    end: u64,
    writer: &Arc<Mutex<Option<Box<dyn BlobWriter>>>>,
    state: &SegmentState,
    cancel: &watch::Receiver<bool>,
    bandwidth: Option<u64>,
    etag: &str,
) -> Result<()> {
    let mut pos = start;
    let mut attempt = 0u32;
    loop {
        if *cancel.borrow() {
            return Err(anyhow!("cancelled"));
        }
        let before = pos;
        let r = fetch_segment_once(
            client, url, start, end, &mut pos, writer, state, cancel, bandwidth, etag,
        )
        .await;
        // The attempt counter resets whenever progress is saved: a connection that
        // drops occasionally during a long download must not fail the job; only
        // consecutive errors without progress are counted.
        if pos > before {
            attempt = 0;
        }
        match r {
            Ok(()) => return Ok(()),
            Err(SegFailure::Fatal(e)) => return Err(e),
            Err(SegFailure::Transient(e)) => {
                if *cancel.borrow() {
                    return Err(anyhow!("cancelled"));
                }
                attempt += 1;
                if attempt > 8 {
                    return Err(e.context(format!(
                        "segment still failing after {} attempts",
                        attempt
                    )));
                }
                let backoff = Duration::from_millis(500 * attempt as u64 * attempt as u64);
                debug!(err = %format!("{e:#}"), attempt, pos, "segment error, will retry with resume");
                tokio::time::sleep(backoff).await;
            }
        }
    }
}

/// A single attempt: streams from position `pos` to `end` (inclusive) and writes to the writer.
async fn fetch_segment_once(
    client: &Client,
    url: &str,
    seg_start: u64,
    end: u64,
    pos: &mut u64,
    writer: &Arc<Mutex<Option<Box<dyn BlobWriter>>>>,
    state: &SegmentState,
    cancel: &watch::Receiver<bool>,
    bandwidth: Option<u64>,
    etag: &str,
) -> std::result::Result<(), SegFailure> {
    let resp = client
        .get_stream(url, Some((*pos, end)))
        .await
        .map_err(|e| SegFailure::Transient(e.context("segment connection")))?;

    // Resume safety: if pos > 0 and the server ignores Range and returns 200, the body
    // starts at byte 0 and would be written at the wrong offset → treat as transient, retry.
    if *pos > 0 && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(SegFailure::Transient(anyhow!(
            "server did not return 206 (cannot resume): {}",
            resp.status()
        )));
    }

    // ETag consistency: if the file changed during the download, start over.
    // HF returns a weak ETag (`W/"…"`) for some files; comparing without normalizing
    // gives a false-positive "ETag changed" error.
    let got_etag = resp
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(norm_etag);
    let want = norm_etag(etag);
    if let (Some(got), true) = (&got_etag, !want.is_empty()) {
        if got != &want {
            return Err(SegFailure::Fatal(anyhow!(
                "ETag changed (file was updated): {etag} → {got}"
            )));
        }
    }

    let mut limiter = bandwidth.map(BandwidthLimiter::new);
    let mut last_report = Instant::now();

    // The segment's last byte: `end` INCLUSIVE (HTTP Range form). pos is the number of
    // bytes written (it should become exclusive end + 1). The segment completes when pos > end_inclusive.
    let expected_end = end; // inclusive

    // Write to disk in 1 MiB batches: instead of a lock + syscall per network chunk
    // (~16 KiB), a few hundred times fewer writes. `pos` = last position written to disk (exclusive).
    const FLUSH_AT: usize = 1024 * 1024;
    let mut buf: Vec<u8> = Vec::with_capacity(FLUSH_AT + 64 * 1024);

    async fn flush(
        writer: &Arc<Mutex<Option<Box<dyn BlobWriter>>>>,
        pos: &mut u64,
        buf: &mut Vec<u8>,
        state: &SegmentState,
        seg_start: u64,
    ) -> std::result::Result<(), SegFailure> {
        if buf.is_empty() {
            return Ok(());
        }
        let mut w = writer.lock().await;
        if let Some(boxed) = w.as_mut() {
            boxed
                .write_at(*pos, buf)
                .await
                .map_err(|e| SegFailure::Fatal(anyhow::Error::new(e).context("disk write")))?;
        }
        *pos += buf.len() as u64;
        buf.clear();
        // Written to disk (from the start of this segment) — this value goes into the resume file.
        state.flushed.store(pos.saturating_sub(seg_start), Ordering::Relaxed);
        Ok(())
    }

    let mut stream = resp.bytes_stream();
    let mut cancel_ref = cancel.clone();
    // If the sender is dropped, `changed()` returns Err immediately; close the branch, otherwise the loop spins.
    let mut cancel_open = true;
    let outcome: std::result::Result<(), SegFailure> = loop {
        if *cancel.borrow() {
            break Err(SegFailure::Fatal(anyhow!("cancelled")));
        }
        // Read timeout: if the server keeps the connection open, the segment must not wait forever.
        let chunk = tokio::select! {
            biased;
            r = cancel_ref.changed(), if cancel_open => {
                if r.is_err() {
                    cancel_open = false;
                    continue;
                }
                if *cancel_ref.borrow() {
                    break Err(SegFailure::Fatal(anyhow!("cancelled")));
                }
                continue;
            }
            r = tokio::time::timeout(Duration::from_secs(60), stream.next()) => match r {
                Ok(Some(Ok(chunk))) => chunk,
                Ok(Some(Err(e))) => {
                    break Err(SegFailure::Transient(anyhow::Error::new(e).context("segment stream")))
                }
                Ok(None) => break Ok(()),
                Err(_) => break Err(SegFailure::Transient(anyhow!("segment read timeout (60 s)"))),
            },
        };
        // Drop bytes past the segment boundary (if the server sends extra, they must not spill into the neighbouring segment).
        let have = *pos + buf.len() as u64;
        let room = (expected_end + 1).saturating_sub(have) as usize;
        let take = chunk.len().min(room);
        if take == 0 {
            if chunk.is_empty() {
                continue;
            }
            break Ok(());
        }
        buf.extend_from_slice(&chunk[..take]);
        state.downloaded.fetch_add(take as u64, Ordering::Relaxed);
        if buf.len() >= FLUSH_AT {
            if let Err(e) = flush(writer, pos, &mut buf, state, seg_start).await {
                break Err(e);
            }
        }
        // The server may not close the connection immediately (keep-alive): stop once the range is full.
        if *pos + buf.len() as u64 > expected_end {
            break Ok(());
        }
        if let Some(l) = limiter.as_mut() {
            l.consume(take as u64).await;
        }
        if last_report.elapsed() > Duration::from_secs(2) {
            last_report = Instant::now();
            debug!(pos = *pos, "segment progressing");
        }
    };

    // Even on error, write the valid bytes received: resume continues from where it stopped.
    let flushed = flush(writer, pos, &mut buf, state, seg_start).await;
    outcome?;
    flushed?;

    // For a full segment pos must equal expected_end + 1; if short, the remaining part is retried.
    if *pos != expected_end + 1 {
        return Err(SegFailure::Transient(anyhow!(
            "segment downloaded incompletely: pos={pos}, expected={}",
            expected_end + 1
        )));
    }
    Ok(())
}

/// Simple bandwidth limiter: don't exceed `bytes_per_sec` bytes per second.
struct BandwidthLimiter {
    bytes_per_sec: u64,
    window_start: Instant,
    window_bytes: u64,
}

impl BandwidthLimiter {
    fn new(bytes_per_sec: u64) -> Self {
        Self {
            bytes_per_sec,
            window_start: Instant::now(),
            window_bytes: 0,
        }
    }
    async fn consume(&mut self, n: u64) {
        self.window_bytes += n;
        let elapsed = self.window_start.elapsed().as_secs_f64();
        if elapsed >= 1.0 {
            self.window_start = Instant::now();
            self.window_bytes = 0;
            return;
        }
        let allowed = (self.bytes_per_sec as f64 * elapsed) as u64;
        if self.window_bytes > allowed {
            let over = self.window_bytes - allowed;
            let sleep = Duration::from_secs_f64(over as f64 / self.bytes_per_sec as f64);
            tokio::time::sleep(sleep).await;
        }
    }
}
