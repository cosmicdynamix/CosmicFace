//! Content-addressed storage: `blobs/sha256/xx/yy/<hex>` files + per repo
//! `repos/{kind}/{repo}/snapshots/<rev>/manifest.json`. Writes go to `_tmp`,
//! the hash is verified, then the file is moved into place with an atomic `rename`.

pub mod store;
pub mod local;
pub mod reindex;
pub mod manifest_cache;

pub use store::{
    parse_range, BlobReader, BlobStore, BlobWriter, ByteStream, Manifest, ManifestEntry, RangeReq,
    RepoMeta, SnapshotInfo, StoreError,
};
pub use local::LocalStore;
pub mod smb;
