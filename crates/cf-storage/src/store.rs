//! Storage abstraction: BlobStore (async, backend-independent), Manifest, RepoMeta.
//!
//! Design:
//! - Blobs are content-addressed: `blobs/sha256/ab/cd/<hex>`. Same content, single copy.
//! - Writes go to `_tmp`, then into place with an atomic rename after sha256 verification.
//! - Manifest + meta as JSON per repo (the catalog can be rebuilt from the NAS with `reindex`).
//! - Phase 1 has a single backend: `LocalStore`; native SMB will be added in Phase 3.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("IO: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("verification failed ({what}): expected {expected}, found {actual}")]
    Verify {
        what: &'static str,
        expected: String,
        actual: String,
    },
    #[error("store error: {0}")]
    Other(String),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Blob read interface (with seek). `len` knows the size; `read_at` reads fully or errors.
#[async_trait]
pub trait BlobReader: Send + Sync {
    fn len(&self) -> u64;
    async fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> Result<usize>;

    /// Gives the `[start, start+len)` range as a byte stream (for the HTTP body).
    /// Default: 256 KiB chunks via `read_at`. Backends may provide a faster one.
    async fn into_stream(self: Box<Self>, start: u64, len: u64) -> Result<ByteStream>
    where
        Self: 'static,
    {
        let st = futures::stream::try_unfold((self, start, len), |(mut r, pos, left)| async move {
            if left == 0 {
                return Ok(None);
            }
            let mut buf = vec![0u8; (left.min(STREAM_CHUNK as u64)) as usize];
            let n = r.read_at(pos, &mut buf).await.map_err(std::io::Error::other)?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "blob too short"));
            }
            buf.truncate(n);
            Ok(Some((bytes::Bytes::from(buf), (r, pos + n as u64, left - n as u64))))
        });
        Ok(Box::pin(st))
    }
}

/// Byte stream for the HTTP body.
pub type ByteStream =
    std::pin::Pin<Box<dyn futures::Stream<Item = std::io::Result<bytes::Bytes>> + Send>>;

/// Stream chunk size: small chunks (4 KiB) mean many syscalls + polls, a bottleneck on a LAN.
pub const STREAM_CHUNK: usize = 256 * 1024;

#[async_trait]
impl<T: BlobReader + ?Sized + Send + Sync + 'static> BlobReader for Box<T> {
    fn len(&self) -> u64 {
        (**self).len()
    }
    async fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> Result<usize> {
        (**self).read_at(pos, buf).await
    }
    async fn into_stream(self: Box<Self>, start: u64, len: u64) -> Result<ByteStream> {
        (*self).into_stream(start, len).await
    }
}

/// Parsing result of the HTTP `Range` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeReq {
    /// No header / not understood (RFC 9110: an unparseable Range is ignored) → 200 full body.
    Full,
    /// Satisfiable range: `[start, end]` (end inclusive) → 206.
    Partial(u64, u64),
    /// Unsatisfiable → 416.
    Unsatisfiable,
}

/// Parses `bytes=s-e`, `bytes=s-` and `bytes=-n` (last n bytes) forms. Multiple ranges
/// are not supported (returns Full, the client gets the whole body).
pub fn parse_range(header: Option<&str>, size: u64) -> RangeReq {
    let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
        return RangeReq::Full;
    };
    let spec = spec.trim();
    if spec.contains(',') {
        return RangeReq::Full;
    }
    let Some((s, e)) = spec.split_once('-') else {
        return RangeReq::Full;
    };
    let (s, e) = (s.trim(), e.trim());
    if s.is_empty() {
        // Suffix range: the last n bytes.
        let Ok(n) = e.parse::<u64>() else { return RangeReq::Full };
        if n == 0 || size == 0 {
            return RangeReq::Unsatisfiable;
        }
        return RangeReq::Partial(size.saturating_sub(n), size - 1);
    }
    let Ok(start) = s.parse::<u64>() else { return RangeReq::Full };
    let end = if e.is_empty() {
        size.saturating_sub(1)
    } else {
        match e.parse::<u64>() {
            Ok(v) => v.min(size.saturating_sub(1)),
            Err(_) => return RangeReq::Full,
        }
    };
    if start >= size || start > end {
        return RangeReq::Unsatisfiable;
    }
    RangeReq::Partial(start, end)
}

/// Temporary writer: verifies with `finish` and moves atomically.
#[async_trait]
pub trait BlobWriter: Send {
    async fn write_at(&mut self, pos: u64, data: &[u8]) -> Result<()>;
    async fn finish(self: Box<Self>, expected_sha: &str, expected_size: u64) -> Result<Box<dyn BlobReader>>;
}

/// Repo meta information (store JSON: `meta/info.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoMeta {
    pub kind: String,
    pub repo_id: String,
    /// Upstream API response (info).
    #[serde(default)]
    pub info: serde_json::Value,
    /// Card data (cardData).
    #[serde(default)]
    pub card_data: serde_json::Value,
    /// Last known revision.
    #[serde(default)]
    pub revision: Option<String>,
    /// Last change reported by upstream.
    #[serde(default)]
    pub last_modified: Option<String>,
}

/// Manifest entry: file within the snapshot → blob.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// File path (within the snapshot, `/` separated).
    pub path: String,
    /// Blob sha256 (hex).
    pub blob: String,
    pub size: u64,
    /// Upstream ETag: sha256 if LFS, otherwise the git blob sha1.
    pub etag: String,
    /// Whether it is an LFS file.
    pub lfs: bool,
    /// Git blob sha1 (content with the LFSC filter applied); kept in the manifest.
    #[serde(default)]
    pub git_oid: Option<String>,
}

/// Summary of a snapshot (revision) in the store.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotInfo {
    pub revision: String,
    pub files: usize,
    pub size: u64,
    /// Last modification time of the manifest file (unix seconds).
    pub modified: i64,
    /// Number of blobs downloaded for this revision (present in storage).
    pub stored: usize,
}

/// Full file list of a revision (`snapshots/<rev>/manifest.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Manifest {
    pub revision: String,
    pub entries: BTreeMap<String, ManifestEntry>,
}

/// Storage backend.
#[async_trait]
pub trait BlobStore: Send + Sync {
    /// Root directory (informational).
    fn root(&self) -> &Path;

    /// The `repos/{kind}/{repo}` folder path.
    fn repo_dir(&self, kind: &str, repo_id: &str) -> PathBuf;

    /// Does the blob exist + its size.
    async fn blob_stat(&self, sha: &str) -> Result<Option<u64>>;

    /// Opens a blob reader (None if absent).
    async fn blob_open(&self, sha: &str) -> Result<Option<Box<dyn BlobReader>>>;

    /// Starts writing a new blob (temporary file). If the same sha already exists,
    /// returns a reader immediately. `resume=true`: a leftover `.part` on disk with the
    /// same size is NOT deleted, the download continues from where it stopped
    /// (progress file `blob_progress_path`).
    async fn blob_begin_write(&self, sha: &str, size: u64, resume: bool) -> Result<Box<dyn BlobWriter>>;

    /// Progress file for a partial download (bytes written per segment). Default:
    /// `<root>/_tmp/<sha>.progress.json`.
    fn blob_progress_path(&self, sha: &str) -> PathBuf {
        self.root().join("_tmp").join(format!("{sha}.progress.json"))
    }

    /// Reads the manifest (None if absent).
    async fn manifest(&self, kind: &str, repo_id: &str, revision: &str) -> Result<Option<Manifest>>;

    /// Writes the manifest (atomically).
    async fn put_manifest(&self, kind: &str, repo_id: &str, revision: &str, m: &Manifest) -> Result<()>;

    /// Does a locked read-modify-write of the manifest per key (kind, repo, revision).
    /// If `f` returns true the manifest is considered changed and written to disk. If the
    /// manifest is absent it starts from an empty one. Concurrent jobs on the same key are
    /// queued, different keys proceed in parallel (LocalStore implementation; the default
    /// version does an unlocked RMW — unused in practice since the only backend is LocalStore).
    async fn update_manifest(
        &self,
        kind: &str,
        repo_id: &str,
        revision: &str,
        f: &mut (dyn for<'a> FnMut(&'a mut Manifest) -> bool + Send),
    ) -> Result<bool> {
        let mut m = match self.manifest(kind, repo_id, revision).await? {
            Some(m) => m,
            None => Manifest { revision: revision.to_string(), entries: Default::default() },
        };
        if !f(&mut m) {
            return Ok(false);
        }
        self.put_manifest(kind, repo_id, revision, &m).await?;
        Ok(true)
    }

    /// Repo meta (info.json).
    async fn repo_meta(&self, kind: &str, repo_id: &str) -> Result<Option<RepoMeta>>;
    async fn put_repo_meta(&self, kind: &str, repo_id: &str, meta: &RepoMeta) -> Result<()>;

    /// All manifest entries in the store (all revisions).
    async fn list_repo_files(&self, kind: &str, repo_id: &str) -> Result<Vec<ManifestEntry>>;

    /// Deletes a blob from the store (the caller is responsible if it is unreferenced).
    async fn delete_blob(&self, sha: &str) -> Result<()>;

    /// Removes a file entry from a snapshot + writes the manifest. False if the entry is absent.
    async fn remove_entry(&self, kind: &str, repo_id: &str, revision: &str, path: &str) -> Result<bool>;

    /// Deletes all of the repo's data (all snapshots + meta); returns the remaining snapshot count.
    async fn delete_repo(&self, kind: &str, repo_id: &str) -> Result<()>;

    /// The repo's snapshots (revisions) in the store + entry count, with dates.
    async fn list_snapshots(&self, kind: &str, repo_id: &str) -> Result<Vec<SnapshotInfo>>;

    /// Deletes `_tmp` files older than the age limit; returns the bytes deleted.
    async fn cleanup_tmp(&self, max_age_secs: i64) -> Result<u64>;

    /// Free space in the store (if available).
    async fn disk_free(&self) -> Result<Option<u64>>;
}

/// sha256 hasher (incremental).
pub struct Sha256 {
    ctx: sha2::Sha256,
}

impl Sha256 {
    pub fn new() -> Self {
        Self { ctx: <sha2::Sha256 as sha2::Digest>::new() }
    }
    pub fn update(&mut self, data: &[u8]) {
        use sha2::Digest;
        self.ctx.update(data);
    }
    pub fn hex(self) -> String {
        use sha2::Digest;
        hex::encode(self.ctx.finalize())
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

/// git blob sha1 hasher (non-LFS files): `sha1("blob <len>\0" + content)`.
/// The HF tree API returns this value (40 hex) for non-LFS files.
pub struct GitSha1 {
    ctx: sha1::Sha1,
    primed: bool,
    size: u64,
}

impl GitSha1 {
    pub fn new(size: u64) -> Self {
        Self { ctx: <sha1::Sha1 as sha1::Digest>::new(), primed: false, size }
    }
    pub fn update(&mut self, data: &[u8]) {
        use sha1::Digest;
        if !self.primed {
            self.ctx.update(format!("blob {}\0", self.size).as_bytes());
            self.primed = true;
        }
        self.ctx.update(data);
    }
    pub fn hex(self) -> String {
        use sha1::Digest;
        hex::encode(self.ctx.finalize())
    }
}

/// Blob file path: `blobs/sha256/ab/cd/<hex>`
pub fn blob_path(root: &Path, sha: &str) -> PathBuf {
    debug_assert!(valid_blob_id(sha));
    root.join("blobs").join("sha256").join(&sha[0..2]).join(&sha[2..4]).join(sha)
}

/// Blob identifier: lowercase hex, 64 (sha256) or 40 (git sha1) characters.
/// Validated on every input BEFORE building a path: external input (e.g. an Ollama
/// digest) may contain `..`/`/` and could escape the root via `blob_path`.
pub fn valid_blob_id(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Partial download file: `_tmp/<sha>.part`. Fixed name — a restart can continue from
/// the same file. Jobs writing the same sha concurrently are queued within `LocalStore`.
pub fn tmp_path(root: &Path, sha: &str) -> PathBuf {
    root.join("_tmp").join(format!("{sha}.part"))
}

/// Manifest path: `repos/{kind}/{repo}/snapshots/{rev}/manifest.json`
pub fn manifest_path(root: &Path, kind: &str, repo_id: &str, revision: &str) -> PathBuf {
    root.join("repos").join(kind).join(repo_id).join("snapshots").join(revision).join("manifest.json")
}

/// Repo meta path: `repos/{kind}/{repo}/meta/info.json`
pub fn meta_path(root: &Path, kind: &str, repo_id: &str) -> PathBuf {
    root.join("repos").join(kind).join(repo_id).join("meta").join("info.json")
}
