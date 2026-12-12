//! `resolve` endpoints: file serving (HEAD + GET, Range, ETag, X-Repo-Commit).
//!
//! Rules:
//! - The file is served if it is in the store (blob); otherwise 404 +
//!   `X-Error-Code: EntryNotFound`.
//! - HEAD: 200 + size/ETag/X-Linked-* headers, no body.
//! - GET: 200 or 206 (Range), 416 (unsatisfiable range).
//! - ETag: sha256 for LFS, otherwise git sha1 (from the manifest).
//! - X-Repo-Commit: the revision sha.
//! - Errors carry `X-Error-Code` for huggingface_hub's exception mapping
//!   (RepoNotFound / RevisionNotFound / EntryNotFound). transformers detects the
//!   absence of optional files (e.g. `generation_config.json`) via this code.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderValue, ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_TYPE, ETAG};
use axum::http::{HeaderMap, Response, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;

use cf_core::model::RepoKind;
use cf_storage::store::{parse_range, RangeReq};

use crate::api::{hf_error, ApiState};

pub fn resolve_router(state: Arc<ApiState>) -> Router<Arc<ApiState>> {
    Router::new()
        .route("/models/{org}/{name}/resolve/{rev}/{*path}", get(resolve_get).head(resolve_head))
        .route(
            "/datasets/{org}/{name}/resolve/{rev}/{*path}",
            get(resolve_get_dataset).head(resolve_head_dataset),
        )
        .route("/{org}/{name}/resolve/{rev}/{*path}", get(resolve_get).head(resolve_head))
        .with_state(state)
}

/// The resolved file request.
struct Resolved {
    kind: RepoKind,
    repo: String,
    revision: String,
    path: String,
}

async fn resolve(
    state: &ApiState,
    kind: RepoKind,
    repo: &str,
    rev: &str,
    path: &str,
) -> Result<Resolved, Response<Body>> {
    let Some(clean) = cf_core::util::clean_rel(path) else {
        return Err(hf_error("EntryNotFound", "Invalid path"));
    };
    // `rev` is embedded in the repo path (`snapshots/{rev}/manifest.json`); if it
    // passes unvalidated, `..` could escape the repo root.
    if !cf_core::util::valid_rev(rev) {
        return Err(hf_error("RevisionNotFound", &format!("Invalid rev id: {rev}")));
    }
    let id = format!("{}/{}", kind.as_str(), repo);
    let repo_row = match state.catalog.get_repo(&id).await {
        Ok(Some(r)) => r,
        Ok(None) => return Err(hf_error("RepoNotFound", "Repository not found")),
        Err(e) => return Err(internal(&e)),
    };
    if state.catalog.get_extra(&id).await.map(|x| x.hidden).unwrap_or(false) {
        return Err(hf_error("RepoNotFound", "Repository not found"));
    }
    let sha = repo_row.revision.clone().unwrap_or_else(|| "main".to_string());
    let revision = if rev == "main" || rev == sha {
        sha
    } else {
        match state.store.manifest(kind.as_str(), repo, rev).await {
            Ok(Some(_)) => rev.to_string(),
            Ok(None) => return Err(hf_error("RevisionNotFound", &format!("Invalid rev id: {rev}"))),
            Err(e) => return Err(internal(&anyhow::anyhow!(e))),
        }
    };
    Ok(Resolved { kind, repo: repo.to_string(), revision, path: clean })
}

type FileParams = Path<(String, String, String, String)>;

async fn resolve_head(State(state): State<Arc<ApiState>>, Path(p): FileParams) -> Response<Body> {
    head_kind(&state, RepoKind::Model, p).await
}

async fn resolve_head_dataset(State(state): State<Arc<ApiState>>, Path(p): FileParams) -> Response<Body> {
    head_kind(&state, RepoKind::Dataset, p).await
}

async fn resolve_get(State(state): State<Arc<ApiState>>, Path(p): FileParams, headers: HeaderMap) -> Response<Body> {
    get_kind(&state, RepoKind::Model, p, &headers).await
}

async fn resolve_get_dataset(
    State(state): State<Arc<ApiState>>,
    Path(p): FileParams,
    headers: HeaderMap,
) -> Response<Body> {
    get_kind(&state, RepoKind::Dataset, p, &headers).await
}

async fn head_kind(
    state: &ApiState,
    kind: RepoKind,
    (org, name, rev, path): (String, String, String, String),
) -> Response<Body> {
    let r = match resolve(state, kind, &format!("{org}/{name}"), &rev, &path).await {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    match file_info(state, &r).await {
        Ok(Some(info)) => {
            let mut resp = Response::new(Body::empty());
            let h = resp.headers_mut();
            h.insert(CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
            h.insert(CONTENT_LENGTH, HeaderValue::from(info.size));
            file_headers(h, &r, &info);
            resp
        }
        Ok(None) => not_found(),
        Err(e) => internal(&e),
    }
}

async fn get_kind(
    state: &ApiState,
    kind: RepoKind,
    (org, name, rev, path): (String, String, String, String),
    headers: &HeaderMap,
) -> Response<Body> {
    let r = match resolve(state, kind, &format!("{org}/{name}"), &rev, &path).await {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let info = match file_info(state, &r).await {
        Ok(Some(i)) => i,
        Ok(None) => return not_found(),
        Err(e) => return internal(&e),
    };
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (start, end, partial) = match parse_range(range, info.size) {
        RangeReq::Full => (0, info.size.saturating_sub(1), false),
        RangeReq::Partial(s, e) => (s, e, true),
        RangeReq::Unsatisfiable => {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            resp.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{}", info.size)).unwrap(),
            );
            return resp;
        }
    };
    let length = if info.size == 0 { 0 } else { end - start + 1 };
    let reader = match state.store.blob_open(&info.blob).await {
        Ok(Some(rd)) => rd,
        Ok(None) => return not_found(),
        Err(e) => return internal(&anyhow::anyhow!(e)),
    };
    let stream = match reader.into_stream(start, length).await {
        Ok(s) => s,
        Err(e) => return internal(&anyhow::anyhow!(e)),
    };
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = if partial { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    let h = resp.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(CONTENT_LENGTH, HeaderValue::from(length));
    if partial {
        h.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes {start}-{end}/{}", info.size)).unwrap(),
        );
    }
    file_headers(h, &r, &info);
    resp
}

/// Headers shared by HEAD and GET (huggingface_hub builds its cache key from these).
fn file_headers(h: &mut HeaderMap, r: &Resolved, info: &FileHit) {
    if let Ok(v) = HeaderValue::from_str(&format!("\"{}\"", info.etag)) {
        h.insert(ETAG, v);
    }
    if let Ok(v) = HeaderValue::from_str(&r.revision) {
        h.insert("X-Repo-Commit", v);
    }
    if info.lfs {
        if let Ok(v) = HeaderValue::from_str(&format!("\"{}\"", info.blob)) {
            h.insert("X-Linked-ETag", v);
        }
        h.insert("X-Linked-Size", HeaderValue::from(info.size));
    }
    h.insert(ACCEPT_RANGES, HeaderValue::from_static("bytes"));
}

/// File info in the store (manifest + blob presence).
struct FileHit {
    size: u64,
    blob: String,
    etag: String,
    lfs: bool,
}

async fn file_info(state: &ApiState, r: &Resolved) -> anyhow::Result<Option<FileHit>> {
    if let Some(m) = state.store.manifest(r.kind.as_str(), &r.repo, &r.revision).await? {
        if let Some(e) = m.entries.get(&r.path) {
            if let Some(size) = state.store.blob_stat(&e.blob).await? {
                return Ok(Some(FileHit { size, blob: e.blob.clone(), etag: e.etag.clone(), lfs: e.lfs }));
            }
        }
    }
    let id = format!("{}/{}", r.kind.as_str(), &r.repo);
    if let Some(f) = state.catalog.get_file(&id, &r.path).await? {
        if let Some(size) = state.store.blob_stat(&f.blob_sha).await? {
            return Ok(Some(FileHit {
                size,
                blob: f.blob_sha.clone(),
                etag: f.etag.unwrap_or_else(|| f.blob_sha.clone()),
                lfs: f.is_lfs,
            }));
        }
    }
    Ok(None)
}

fn not_found() -> Response<Body> {
    hf_error("EntryNotFound", "Entry not found")
}

fn internal(e: &anyhow::Error) -> Response<Body> {
    tracing::warn!("resolve internal error: {e:#}");
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    (StatusCode::INTERNAL_SERVER_ERROR, h, r#"{"error":"Internal Server Error"}"#).into_response()
}
