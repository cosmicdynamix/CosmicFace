//! Local file system backend: content-addressed blob store + manifest/meta writing.
//!
//! Security: all paths stay within `root` (`..` rejected); atomic writing
//! (`_tmp` → rename); leftover `.part` files are deleted by `cleanup_tmp`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncSeekExt, SeekFrom};

use crate::manifest_cache::ManifestCache;
use crate::store::*;

/// Rehash buffer (P1): with segmented downloads the file is read again; on CIFS
/// small buffers are dominated by syscall overhead, 8 MiB cuts syscalls per read ~8×.
const REHASH_BUF: usize = 8 * 1024 * 1024;

/// Local folder-based store.
pub struct LocalStore {
    root: PathBuf,
    /// Jobs writing the same blob concurrently (parallel jobs in the same repo or two repos):
    /// the second writer waits until the first finishes; then the blob is ready.
    writing: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    /// In-memory manifest cache + per-(repo, rev) write lock (P2/P4).
    manifests: ManifestCache,
}

impl LocalStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            writing: Arc::new(std::sync::Mutex::new(Default::default())),
            manifests: ManifestCache::new(),
        }
    }

    /// Loads the manifest from the cache or disk; if read from disk, writes it to the cache.
    /// A copy from memory (P2) instead of a disk read (CIFS network round trip) per blob request.
    async fn manifest_load(&self, kind: &str, repo_id: &str, revision: &str) -> Result<Option<Manifest>> {
        if let Some(m) = self.manifests.get(kind, repo_id, revision).await {
            return Ok(Some(m));
        }
        let p = manifest_path(&self.root, kind, repo_id, revision);
        match fs::read_to_string(&p).await {
            Ok(text) => {
                let m: Manifest = serde_json::from_str(&text)?;
                self.manifests.put(kind, repo_id, revision, &m).await;
                Ok(Some(m))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Prepares the store root (folders).
    pub async fn init(&self) -> Result<()> {
        for d in ["blobs/sha256", "_tmp", "_catalog"] {
            fs::create_dir_all(self.root.join(d)).await?;
        }
        Ok(())
    }

    /// Temporary file path when writing a manifest/JSON (in the same directory, for an atomic rename).
    fn atomic_tmp(&self, p: &Path) -> PathBuf {
        let mut s = p.as_os_str().to_os_string();
        s.push(".tmp");
        PathBuf::from(s)
    }

    async fn write_atomic(&self, p: &Path, bytes: &[u8]) -> Result<()> {
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp = self.atomic_tmp(p);
        fs::write(&tmp, bytes).await?;
        fs::rename(&tmp, p).await?;
        Ok(())
    }

    fn repo_dir_inner(&self, kind: &str, repo_id: &str) -> PathBuf {
        self.root.join("repos").join(kind).join(repo_id)
    }
}

#[async_trait]
impl BlobStore for LocalStore {
    fn root(&self) -> &Path {
        &self.root
    }

    fn repo_dir(&self, kind: &str, repo_id: &str) -> PathBuf {
        self.repo_dir_inner(kind, repo_id)
    }

    async fn blob_stat(&self, sha: &str) -> Result<Option<u64>> {
        if !valid_blob_id(sha) {
            return Ok(None);
        }
        let p = blob_path(&self.root, sha);
        match fs::metadata(&p).await {
            Ok(m) if m.is_file() => Ok(Some(m.len())),
            _ => Ok(None),
        }
    }

    async fn blob_open(&self, sha: &str) -> Result<Option<Box<dyn BlobReader>>> {
        if !valid_blob_id(sha) {
            return Ok(None);
        }
        let p = blob_path(&self.root, sha);
        match File::open(&p).await {
            Ok(f) => {
                let len = f.metadata().await?.len();
                Ok(Some(Box::new(LocalReader { f, len })))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    async fn blob_begin_write(&self, sha: &str, size: u64, resume: bool) -> Result<Box<dyn BlobWriter>> {
        if !valid_blob_id(sha) {
            return Err(StoreError::InvalidPath(format!("invalid blob id: {sha}")));
        }
        let dst = blob_path(&self.root, sha);
        // Another job is writing the same sha: wait for it to finish (then it is either ready or our turn comes).
        loop {
            if let Some(len) = self.blob_stat(sha).await? {
                if len == size {
                    if let Some(r) = self.blob_open(sha).await? {
                        return Ok(Box::new(AlreadyPresent { r }));
                    }
                }
            }
            {
                let mut w = self.writing.lock().unwrap();
                if !w.contains(sha) {
                    w.insert(sha.to_string());
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        let guard = WriterGuard { sha: sha.to_string(), set: self.writing.clone() };
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).await?;
        }
        let tmp = tmp_path(&self.root, sha);
        if let Some(parent) = tmp.parent() {
            fs::create_dir_all(parent).await?;
        }
        let state = self.blob_progress_path(sha);
        // Resume: only trusted if there is a .part with the right size AND a progress file.
        let resumable = resume
            && fs::metadata(&tmp).await.map(|m| m.is_file() && m.len() == size).unwrap_or(false)
            && fs::metadata(&state).await.map(|m| m.is_file()).unwrap_or(false);
        if !resumable {
            let _ = fs::remove_file(&tmp).await;
            let _ = fs::remove_file(&state).await;
        }
        let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&tmp).await?;
        f.set_len(size).await?;
        let file = Arc::new(f.into_std().await);

        // The hash state starts from scratch (P1): if writes arrive in order (a single-segment
        // download or the prefix of segment 0) the bytes are hashed as they are written;
        // `finish` only reads the rest from disk. With multiple segments, out-of-order writes
        // advance it up to the prefix, and finish re-reads the remainder. Verification never
        // loosens: `finish` still compares the computed hash against the expected
        // sha256 (LFS) / git-sha1 (others); the incremental hash is only a FAST path that
        // lowers the cost of re-reading from disk.
        Ok(Box::new(LocalWriter {
            file,
            hash: Some(HashState { sha256: Sha256::new(), git: GitSha1::new(size), pos: 0 }),
            size,
            tmp,
            dst,
            guard,
            progress: Some(state),
        }))
    }

    async fn manifest(&self, kind: &str, repo_id: &str, revision: &str) -> Result<Option<Manifest>> {
        self.manifest_load(kind, repo_id, revision).await
    }

    async fn put_manifest(&self, kind: &str, repo_id: &str, revision: &str, m: &Manifest) -> Result<()> {
        let p = manifest_path(&self.root, kind, repo_id, revision);
        let bytes = serde_json::to_vec_pretty(m)?;
        self.write_atomic(&p, &bytes).await?;
        // The cache is updated AFTER the disk write: readers never see un-persisted data.
        self.manifests.put(kind, repo_id, revision, m).await;
        Ok(())
    }

    /// Locked read-modify-write per key (kind, repo, rev) (P4): in the old behaviour
    /// workers waited under a SINGLE global lock; now different repos can write in parallel.
    async fn update_manifest(
        &self,
        kind: &str,
        repo_id: &str,
        revision: &str,
        f: &mut (dyn for<'a> FnMut(&'a mut Manifest) -> bool + Send),
    ) -> Result<bool> {
        let lk = self.manifests.lock(kind, repo_id, revision).await;
        let _g = lk.lock().await;
        let mut m = self
            .manifest_load(kind, repo_id, revision)
            .await?
            .unwrap_or_else(|| Manifest { revision: revision.to_string(), entries: Default::default() });
        if !f(&mut m) {
            return Ok(false);
        }
        let p = manifest_path(&self.root, kind, repo_id, revision);
        let bytes = serde_json::to_vec_pretty(&m)?;
        self.write_atomic(&p, &bytes).await?;
        self.manifests.put(kind, repo_id, revision, &m).await;
        Ok(true)
    }

    async fn repo_meta(&self, kind: &str, repo_id: &str) -> Result<Option<RepoMeta>> {
        let p = meta_path(&self.root, kind, repo_id);
        match fs::read_to_string(&p).await {
            Ok(text) => serde_json::from_str(&text).map(Some).map_err(Into::into),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    async fn put_repo_meta(&self, kind: &str, repo_id: &str, meta: &RepoMeta) -> Result<()> {
        let p = meta_path(&self.root, kind, repo_id);
        let bytes = serde_json::to_vec_pretty(meta)?;
        self.write_atomic(&p, &bytes).await
    }

    async fn list_repo_files(&self, kind: &str, repo_id: &str) -> Result<Vec<ManifestEntry>> {
        let mut out = Vec::new();
        let base = self.repo_dir_inner(kind, repo_id).join("snapshots");
        let mut rd = match fs::read_dir(&base).await {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        while let Some(ent) = rd.next_entry().await? {
            let mf = ent.path().join("manifest.json");
            if mf.is_file() {
                if let Ok(text) = fs::read_to_string(&mf).await {
                    if let Ok(m) = serde_json::from_str::<Manifest>(&text) {
                        out.extend(m.entries.into_values());
                    }
                }
            }
        }
        Ok(out)
    }

    async fn delete_blob(&self, sha: &str) -> Result<()> {
        if !valid_blob_id(sha) {
            return Err(StoreError::InvalidPath(format!("invalid blob id: {sha}")));
        }
        let p = blob_path(&self.root, sha);
        match fs::remove_file(&p).await {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    async fn remove_entry(&self, kind: &str, repo_id: &str, revision: &str, path: &str) -> Result<bool> {
        // Under the key lock: no race with concurrent manifest writers (workers).
        let path = path.to_string();
        self.update_manifest(kind, repo_id, revision, &mut move |m| m.entries.remove(&path).is_some())
            .await
    }

    async fn delete_repo(&self, kind: &str, repo_id: &str) -> Result<()> {
        let dir = self.repo_dir_inner(kind, repo_id);
        let res = match fs::remove_dir_all(&dir).await {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        };
        // The manifests for this repo in the cache are dropped (otherwise the deleted
        // store would keep being served from the cache).
        self.manifests.remove_repo(kind, repo_id).await;
        res
    }

    async fn list_snapshots(&self, kind: &str, repo_id: &str) -> Result<Vec<SnapshotInfo>> {
        let mut out = Vec::new();
        let base = self.repo_dir_inner(kind, repo_id).join("snapshots");
        let mut rd = match fs::read_dir(&base).await {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
            Err(e) => return Err(e.into()),
        };
        while let Some(ent) = rd.next_entry().await? {
            let mf = ent.path().join("manifest.json");
            if !mf.is_file() {
                continue;
            }
            let Ok(text) = fs::read_to_string(&mf).await else { continue };
            let Ok(m) = serde_json::from_str::<Manifest>(&text) else { continue };
            let modified = fs::metadata(&mf)
                .await
                .ok()
                .and_then(|md| md.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let mut size = 0;
            let mut stored = 0;
            for e in m.entries.values() {
                size += e.size;
                if self.blob_stat(&e.blob).await?.is_some() {
                    stored += 1;
                }
            }
            out.push(SnapshotInfo {
                revision: m.revision.clone(),
                files: m.entries.len(),
                size,
                modified,
                stored,
            });
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified));
        Ok(out)
    }

    async fn cleanup_tmp(&self, max_age_secs: i64) -> Result<u64> {
        let dir = self.root.join("_tmp");
        let mut freed = 0u64;
        let cutoff = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64)
            .saturating_sub(max_age_secs);
        let mut rd = match fs::read_dir(&dir).await {
            Ok(rd) => rd,
            Err(_) => return Ok(0),
        };
        while let Some(ent) = rd.next_entry().await? {
            let path = ent.path();
            let meta = match ent.metadata().await {
                Ok(m) => m,
                Err(_) => continue,
            };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            if mtime < cutoff {
                let len = meta.len();
                if fs::remove_file(&path).await.is_ok() {
                    freed += len;
                }
            }
        }
        Ok(freed)
    }

    async fn disk_free(&self) -> Result<Option<u64>> {
        // P5: statvfs is a blocking syscall; if a CIFS mount hangs it blocks a tokio
        // worker → move it to the thread pool (spawn_blocking).
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || -> Option<u64> {
            #[cfg(target_os = "linux")]
            {
                let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
                let Ok(cstr) = std::ffi::CString::new(root.as_os_str().to_string_lossy().as_bytes().to_vec()) else {
                    return None;
                };
                let rc = unsafe { libc::statvfs(cstr.as_ptr(), &mut stat) };
                if rc == 0 {
                    return Some((stat.f_bavail as u64) * (stat.f_frsize as u64));
                }
            }
            None
        })
        .await
        .map_err(|e| StoreError::Other(format!("disk_free task: {e}")))
    }
}

// ------------------------------------------------------------------ reader/writer

struct LocalReader {
    f: File,
    len: u64,
}

#[async_trait]
impl BlobReader for LocalReader {
    fn len(&self) -> u64 {
        self.len
    }
    async fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> Result<usize> {
        if pos >= self.len {
            return Ok(0);
        }
        self.f.seek(SeekFrom::Start(pos)).await?;
        let n = self.f.read(buf).await?;
        if n == 0 {
            return Err(StoreError::Other("could not read blob (EOF)".into()));
        }
        Ok(n)
    }

    /// Fast path: a single seek + `take` + ReaderStream with a 256 KiB buffer.
    async fn into_stream(self: Box<Self>, start: u64, len: u64) -> Result<ByteStream> {
        let Self { mut f, .. } = *self;
        f.seek(SeekFrom::Start(start)).await?;
        let rd = tokio::io::BufReader::with_capacity(STREAM_CHUNK, f.take(len));
        Ok(Box::pin(tokio_util::io::ReaderStream::with_capacity(rd, STREAM_CHUNK)))
    }
}

/// Sequential summary state: bytes up to `pos` have been hashed.
/// Because segment 0 (and a single-segment download) arrive in order, most bytes are
/// hashed as they are written; `finish` only reads the remaining part from disk.
struct HashState {
    sha256: Sha256,
    git: GitSha1,
    pos: u64,
}

/// Temporary writer: positional writes (`pwrite`) — no shared cursor, so parallel
/// segments cannot disturb each other's offset. Verifies with `finish` and moves atomically.
struct LocalWriter {
    file: Arc<std::fs::File>,
    hash: Option<HashState>,
    size: u64,
    tmp: PathBuf,
    dst: PathBuf,
    /// Guarantees removal from the set of same-sha writers (even on error/cancel paths).
    guard: WriterGuard,
    /// Progress file to delete when the download finishes (single owner).
    progress: Option<PathBuf>,
}

struct WriterGuard {
    sha: String,
    set: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
}

impl Drop for WriterGuard {
    fn drop(&mut self) {
        if let Ok(mut m) = self.set.lock() {
            m.remove(&self.sha);
        }
    }
}

#[async_trait]
impl BlobWriter for LocalWriter {
    async fn write_at(&mut self, pos: u64, data: &[u8]) -> Result<()> {
        if pos.checked_add(data.len() as u64).is_none_or(|end| end > self.size) {
            return Err(StoreError::Other(format!(
                "write exceeds file boundary: {pos}+{} > {}",
                data.len(),
                self.size
            )));
        }
        let file = self.file.clone();
        let data = data.to_vec();
        let mut hs = self.hash.take();
        let hs = tokio::task::spawn_blocking(move || -> std::io::Result<Option<HashState>> {
            use std::os::unix::fs::FileExt;
            file.write_all_at(&data, pos)?;
            if let Some(h) = hs.as_mut() {
                if h.pos == pos {
                    // Sequential write: hash the bytes as they are written (P1 fast path).
                    h.sha256.update(&data);
                    h.git.update(&data);
                    h.pos += data.len() as u64;
                } else if pos < h.pos {
                    // Rewrite into an already-hashed region (doesn't happen in the download
                    // model; defensive): the incremental hash can no longer be guaranteed to
                    // match the on-disk content → invalidate it,
                    // let finish re-read and recompute from the start.
                    hs = None;
                }
                // pos > h.pos: out-of-order segment write — the prefix hash stays valid,
                // finish reads the remainder from disk.
            }
            Ok(hs)
        })
        .await
        .map_err(|e| StoreError::Other(format!("write task: {e}")))??;
        self.hash = hs;
        Ok(())
    }

    async fn finish(self: Box<Self>, expected_sha: &str, expected_size: u64) -> Result<Box<dyn BlobReader>> {
        let Self { file, hash, size, tmp, dst, guard, progress } = *self;
        if size != expected_size {
            let _ = fs::remove_file(&tmp).await;
            return Err(StoreError::Verify {
                what: "size",
                expected: expected_size.to_string(),
                actual: size.to_string(),
            });
        }
        // Hash the rest + persist to disk (fsync before rename: no partial blob on a crash).
        // P1: the incremental hash (in-order bytes during writes) here reads only the REMAINDER.
        // With multi-segment downloads this re-read is unavoidable (segments arrive out of order
        // so the incremental hash cannot advance in a single pass); to lower the cost:
        // - 8 MiB buffer: bytes per syscall/policy ~8× more (old: 1 MiB),
        // - posix_fadvise(SEQUENTIAL): tell the kernel "will be read sequentially", so CIFS/NFS
        //   set up caching and prefetch behaviour per read accordingly. File systems that
        //   don't support it return an error — the result is ignored, verification is unaffected.
        let hs = tokio::task::spawn_blocking(move || -> std::io::Result<HashState> {
            use std::os::unix::fs::FileExt;
            let mut h = hash.unwrap_or(HashState {
                sha256: Sha256::new(),
                git: GitSha1::new(size),
                pos: 0,
            });
            if h.pos < size {
                #[cfg(target_os = "linux")]
                unsafe {
                    use std::os::unix::io::AsRawFd;
                    libc::posix_fadvise(file.as_raw_fd(), h.pos as i64, (size - h.pos) as i64, libc::POSIX_FADV_SEQUENTIAL);
                }
                let mut buf = vec![0u8; REHASH_BUF];
                while h.pos < size {
                    let want = ((size - h.pos) as usize).min(buf.len());
                    let n = file.read_at(&mut buf[..want], h.pos)?;
                    if n == 0 {
                        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "blob too short"));
                    }
                    h.sha256.update(&buf[..n]);
                    h.git.update(&buf[..n]);
                    h.pos += n as u64;
                }
            }
            file.sync_all()?;
            Ok(h)
        })
        .await
        .map_err(|e| StoreError::Other(format!("verification task: {e}")))??;

        // Expected identity is sha256 (LFS, 64 hex) or git blob sha1 (non-LFS, 40 hex).
        let is_sha1 = expected_sha.len() == 40;
        let got = if is_sha1 { hs.git.hex() } else { hs.sha256.hex() };
        if !got.eq_ignore_ascii_case(expected_sha) {
            let _ = fs::remove_file(&tmp).await;
            return Err(StoreError::Verify {
                what: if is_sha1 { "git-sha1" } else { "sha256" },
                expected: expected_sha.to_string(),
                actual: got,
            });
        }
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).await?;
        }
        fs::rename(&tmp, &dst).await?;
        if let Some(p) = progress {
            let _ = fs::remove_file(p).await;
        }
        drop(guard);
        let f = File::open(&dst).await?;
        Ok(Box::new(LocalReader { f, len: expected_size }))
    }
}

/// When the blob is already in the store: a wrapper that ignores write requests and
/// returns a reader on finish.
struct AlreadyPresent {
    r: Box<dyn BlobReader>,
}

#[async_trait]
impl BlobWriter for AlreadyPresent {
    async fn write_at(&mut self, _pos: u64, _data: &[u8]) -> Result<()> {
        Ok(())
    }
    async fn finish(self: Box<Self>, _expected_sha: &str, _expected_size: u64) -> Result<Box<dyn BlobReader>> {
        Ok(self.r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha256_hex(d: &[u8]) -> String {
        let mut h = Sha256::new();
        h.update(d);
        h.hex()
    }

    /// Parallel segments write out of order and interleaved: the content must be preserved exactly.
    #[tokio::test]
    async fn out_of_order_writes_verify() {
        let dir = std::env::temp_dir().join(format!("cf-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = LocalStore::new(&dir);
        store.init().await.unwrap();

        let data: Vec<u8> = (0..3_000_017u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let sha = sha256_hex(&data);
        let size = data.len() as u64;
        let mut w = store.blob_begin_write(&sha, size, false).await.unwrap();

        // 4 segments, write the pieces round-robin: a typical parallel download pattern.
        let seg = data.len() / 4;
        let bounds: Vec<(usize, usize)> =
            (0..4).map(|i| (i * seg, if i == 3 { data.len() } else { (i + 1) * seg })).collect();
        let mut cur: Vec<usize> = bounds.iter().map(|b| b.0).collect();
        loop {
            let mut progressed = false;
            for i in (0..4).rev() {
                let (_, end) = bounds[i];
                if cur[i] < end {
                    let n = (end - cur[i]).min(16_411);
                    w.write_at(cur[i] as u64, &data[cur[i]..cur[i] + n]).await.unwrap();
                    cur[i] += n;
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        let r = w.finish(&sha, size).await.unwrap();
        assert_eq!(r.len(), size);

        // Range read via the stream.
        use futures::TryStreamExt;
        let rd = store.blob_open(&sha).await.unwrap().unwrap();
        let chunks: Vec<bytes::Bytes> = rd.into_stream(1000, 500_000).await.unwrap().try_collect().await.unwrap();
        let got: Vec<u8> = chunks.concat();
        assert_eq!(&got[..], &data[1000..501_000]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn git_sha1_verify() {
        let dir = std::env::temp_dir().join(format!("cf-test-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = LocalStore::new(&dir);
        store.init().await.unwrap();
        // `printf 'hello\n' | git hash-object --stdin`
        let oid = "ce013625030ba8dba906f756967f9e9ca394464a";
        let mut w = store.blob_begin_write(oid, 6, false).await.unwrap();
        w.write_at(0, b"hello\n").await.unwrap();
        w.finish(oid, 6).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A REWRITE into an already-hashed region must invalidate: finish must reject
    /// the verification (the incremental hash fast path must not weaken integrity).
    #[tokio::test]
    async fn rewrite_of_hashed_region_invalidates_incremental_hash() {
        let dir = std::env::temp_dir().join(format!("cf-test-inv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = LocalStore::new(&dir);
        store.init().await.unwrap();

        let data: Vec<u8> = (0..1_000_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let sha = sha256_hex(&data);
        let size = data.len() as u64;
        let mut w = store.blob_begin_write(&sha, size, false).await.unwrap();
        // Written entirely in order → the incremental hash covers the whole file.
        w.write_at(0, &data).await.unwrap();
        // DIFFERENT content into the same region: the disk is no longer `data`.
        let bogus: Vec<u8> = data.iter().map(|b| b ^ 0xff).collect();
        w.write_at(0, &bogus).await.unwrap();
        let res = w.finish(&sha, size).await;
        assert!(matches!(res, Err(StoreError::Verify { .. })), "expected a verification error");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Manifest write → read round trip: after put_manifest the manifest must return the new
    /// entry, update_manifest must add to it (cache consistent with disk).
    #[tokio::test]
    async fn manifest_cache_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cf-test-mf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = LocalStore::new(&dir);
        store.init().await.unwrap();
        let entry = ManifestEntry {
            path: "a.bin".into(),
            blob: "0".repeat(64),
            size: 10,
            etag: "e".into(),
            lfs: true,
            git_oid: None,
        };
        assert!(store.manifest("model", "org/repo", "rev1").await.unwrap().is_none());
        let mut m = Manifest { revision: "rev1".into(), entries: Default::default() };
        m.entries.insert(entry.path.clone(), entry.clone());
        store.put_manifest("model", "org/repo", "rev1", &m).await.unwrap();
        let got = store.manifest("model", "org/repo", "rev1").await.unwrap().unwrap();
        assert_eq!(got.entries.get("a.bin").unwrap().blob, "0".repeat(64));
        // update_manifest: add a second entry (locked RMW) — both cache and disk up to date.
        let changed = store
            .update_manifest("model", "org/repo", "rev1", &mut |m| {
                m.entries.insert("b.bin".into(), entry.clone());
                true
            })
            .await
            .unwrap();
        assert!(changed);
        let got = store.manifest("model", "org/repo", "rev1").await.unwrap().unwrap();
        assert_eq!(got.entries.len(), 2);
        // The file on disk must also be up to date (no cache on restart):
        let text = std::fs::read_to_string(manifest_path(store.root(), "model", "org/repo", "rev1")).unwrap();
        assert!(text.contains("b.bin"));
        // delete_repo must drop the cache.
        store.delete_repo("model", "org/repo").await.unwrap();
        assert!(store.manifest("model", "org/repo", "rev1").await.unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Concurrent update_manifest calls on the same key must serialize: neither
    /// addition may be lost (without a lock the RMW race would overwrite one).
    #[tokio::test]
    async fn update_manifest_same_key_serializes() {
        let dir = std::env::temp_dir().join(format!("cf-test-lk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(LocalStore::new(&dir));
        store.init().await.unwrap();
        let mut handles = Vec::new();
        for (i, path) in ["one.bin", "two.bin", "three.bin"].iter().enumerate() {
            let s = store.clone();
            let path = path.to_string();
            handles.push(tokio::spawn(async move {
                let entry = ManifestEntry {
                    path: path.clone(),
                    blob: format!("{i:0>64}"),
                    size: 1,
                    etag: "e".into(),
                    lfs: false,
                    git_oid: None,
                };
                s.update_manifest("model", "org/r", "main", &mut move |m| {
                    m.entries.insert(path.clone(), entry.clone());
                    true
                })
                .await
            }));
        }
        for h in handles {
            h.await.unwrap().unwrap();
        }
        let m = store.manifest("model", "org/r", "main").await.unwrap().unwrap();
        assert_eq!(m.entries.len(), 3, "concurrent update was lost");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The lock is per key: while one key is held, ANOTHER key locks freely
    /// (the global lock was removed), the same key waits.
    #[tokio::test]
    async fn manifest_cache_lock_is_per_key() {
        let cache = crate::manifest_cache::ManifestCache::new();
        let la = cache.lock("model", "org/a", "main").await;
        let ga = la.lock().await; // org/a lock held
        let lb = cache.lock("model", "org/b", "main").await;
        assert!(lb.try_lock().is_ok(), "a different key must not wait");
        let la2 = cache.lock("model", "org/a", "main").await;
        assert!(la2.try_lock().is_err(), "the same key must stay locked");
        drop(ga);
        assert!(la2.try_lock().is_ok(), "must be acquirable once the lock is released");
    }

    #[test]
    fn range_parsing() {
        use crate::store::{parse_range, RangeReq::*};
        assert_eq!(parse_range(None, 100), Full);
        assert_eq!(parse_range(Some("bytes=0-9"), 100), Partial(0, 9));
        assert_eq!(parse_range(Some("bytes=90-"), 100), Partial(90, 99));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Partial(90, 99));
        assert_eq!(parse_range(Some("bytes=50-500"), 100), Partial(50, 99));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=9-3"), 100), Unsatisfiable);
        assert_eq!(parse_range(Some("bytes=0-1,5-6"), 100), Full);
        assert_eq!(parse_range(Some("items=0-1"), 100), Full);
    }
}
