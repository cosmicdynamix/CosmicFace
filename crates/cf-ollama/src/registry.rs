//! OCI registry endpoints (Ollama-compatible).
//!
//! Name/resolver: `cosmicface.lan:8080/{user}/{repo}:{quant}` → `ollama pull` compatible.
//! The GGUF file is read from the blob store; the manifest JSON is generated on the fly.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderValue, CONTENT_LENGTH, CONTENT_TYPE, ETAG};
use axum::http::HeaderMap;
use axum::http::{Response, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use serde_json::json;

use cf_core::Catalog;
use cf_jobs::EventBus;
use cf_storage::store::BlobStore;

/// Access to the Ollama registry state.
pub struct ApiState {
    pub catalog: Arc<Catalog>,
    pub store: Arc<dyn BlobStore>,
    pub events: Arc<EventBus>,
    pub queue: Arc<cf_jobs::Queue>,
    /// Generated OCI config blobs (digest hex → JSON). Filled on manifest requests;
    /// since the content is derived deterministically from the GGUF digest, losing
    /// them on restart is harmless.
    pub configs: std::sync::Mutex<std::collections::HashMap<String, bytes::Bytes>>,
    /// Client token check (open to everyone when enforcement is off).
    pub auth: Arc<cf_auth::Auth>,
}

pub fn router(state: Arc<ApiState>) -> Router {
    Router::new()
        .route("/v2/", get(ping))
        .route("/v2", get(ping))
        .route("/v2/{org}/{name}/manifests/{tag}", get(manifest))
        .route("/v2/{org}/{name}/blobs/{digest}", get(blob))
        // Short name: models given an "Ollama short name" in the dashboard can be
        // pulled as a single segment, `host/inkling:IQ3_S` style (Ollama naming
        // wants `namespace/name`, so both forms are supported).
        .route("/v2/{alias}/manifests/{tag}", get(manifest_alias))
        .route("/v2/{alias}/blobs/{digest}", get(blob_alias))
        .layer(axum::middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state)
}

/// OCI client token check. The `/v2/` probe (ping) may be done without a token:
/// `docker`/`ollama` try it first and enter the auth flow if they get a 401.
///
/// The real client IP is resolved via [`cf_auth::net::client_ip`]: XFF is only
/// consulted when the TCP peer address is in a trusted proxy range
/// (`COSMICFACE_TRUSTED_PROXIES`); if there is no peer address (ConnectInfo not
/// attached) the client is not considered LAN.
async fn require_token(
    State(state): State<Arc<ApiState>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = req.uri().path();
    let ping = path == "/v2/" || path == "/v2";
    let peer = req
        .extensions()
        .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0);
    let client_ip = cf_auth::net::client_ip(peer, req.headers());
    if state.auth.check_client_ip(req.headers(), client_ip).await {
        return next.run(req).await;
    }
    if ping {
        // 401 + WWW-Authenticate: the client retries with the token in the Authorization header.
        let mut resp = (StatusCode::UNAUTHORIZED, "").into_response();
        resp.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static(r#"Bearer realm="CosmicFace""#),
        );
        return resp;
    }
    let mut resp = (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({ "errors": [{ "code": "UNAUTHORIZED", "message": "invalid or missing API token" }] })),
    )
        .into_response();
    resp.headers_mut().insert(
        header::WWW_AUTHENTICATE,
        HeaderValue::from_static(r#"Bearer realm="CosmicFace""#),
    );
    resp
}

async fn ping() -> impl IntoResponse {
    StatusCode::OK
}

/// Blob by short name: since the digest is already a content address, no alias mapping is needed.
async fn blob_alias(
    State(state): State<Arc<ApiState>>,
    Path((_alias, digest)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response<Body> {
    blob(State(state), Path((String::new(), String::new(), digest)), headers).await
}

async fn manifest_alias(
    State(state): State<Arc<ApiState>>,
    Path((alias, tag)): Path<(String, String)>,
) -> Response<Body> {
    // `inkling` → repo id (model/org/name) — the short name from the edit tab.
    let ids = match state.catalog.repo_ids_for_alias(&alias).await {
        Ok(v) => v,
        Err(e) => return error_response(&e),
    };
    match ids.as_slice() {
        [] => not_found(&format!("short name not found: {alias}")),
        [one] => manifest_for(State(state), one.clone(), tag).await,
        _ => not_found(&format!("short name matches multiple repos: {alias}")),
    }
}

/// `GET /v2/{name}/manifests/{tag}` — OCI manifest.
/// name: `user/repo`, tag: quant name (e.g. Q4_K_M).
async fn manifest(State(state): State<Arc<ApiState>>, Path((org, name, tag)): Path<(String, String, String)>) -> Response<Body> {
    manifest_for(State(state), format!("model/{org}/{name}"), tag).await
}

async fn manifest_for(State(state): State<Arc<ApiState>>, repo_id: String, tag: String) -> Response<Body> {
    // Hidden repos are invisible to clients (like on the HF endpoints; "Hide" from
    // the dashboard). A repo whose manifest cannot be fetched cannot be pulled;
    // since blobs are content-addressed, access is already tied to the manifest.
    if state.catalog.get_extra(&repo_id).await.map(|x| x.hidden).unwrap_or(false) {
        return not_found("repository not found");
    }
    let files = match state.catalog.list_files(&repo_id).await {
        Ok(f) => f,
        Err(e) => return error_response(&e),
    };
    // Only GGUFs that are in the store with sha256 ids (LFS); split
    // (-00001-of-0000N) files do not fit a single-layer manifest and are skipped.
    let ggufs: Vec<_> = files
        .iter()
        .filter(|f| f.stored && f.path.to_ascii_lowercase().ends_with(".gguf"))
        .filter(|f| cf_storage::store::valid_blob_id(&f.blob_sha) && f.blob_sha.len() == 64)
        .filter(|f| !f.path.contains("-of-0"))
        .filter(|f| !f.path.rsplit('/').next().unwrap_or("").to_ascii_lowercase().starts_with("mmproj"))
        .collect();
    let stem = |p: &str| -> String {
        let base = p.rsplit('/').next().unwrap_or(p);
        base.rsplit_once('.').map(|(a, _)| a).unwrap_or(base).to_ascii_lowercase()
    };
    let t = tag.to_ascii_lowercase();
    // Priority: exact name → `-{tag}` suffix (e.g. `…-Q4_K_M`) → contains. `latest`: Q4_K_M, else the first.
    let gguf = if t == "latest" {
        ggufs.iter().find(|f| stem(&f.path).ends_with("q4_k_m")).or(ggufs.first())
    } else {
        ggufs
            .iter()
            .find(|f| stem(&f.path) == t)
            .or_else(|| ggufs.iter().find(|f| stem(&f.path).ends_with(&format!("-{t}"))))
            .or_else(|| ggufs.iter().find(|f| stem(&f.path).contains(&t)))
    };
    let Some(gguf) = gguf else {
        return not_found(&format!("no GGUF in the store for {repo_id}:{tag}"));
    };
    let size = match state.store.blob_stat(&gguf.blob_sha).await {
        Ok(Some(s)) => s,
        _ => return not_found(&format!("blob missing: {}", gguf.blob_sha)),
    };
    let digest = format!("sha256:{}", gguf.blob_sha);

    // The Ollama config blob is JSON (not GGUF): generated separately and served under its own sha256.
    let config = json!({
        "model_format": "gguf",
        "model_family": "",
        "model_families": null,
        "model_type": "",
        "file_type": "",
        "architecture": "amd64",
        "os": "linux",
        "rootfs": { "type": "layers", "diff_ids": [digest] },
    })
    .to_string();
    let config_hex = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(config.as_bytes()))
    };
    let config_len = config.len();
    if let Ok(mut m) = state.configs.lock() {
        m.insert(config_hex.clone(), bytes::Bytes::from(config));
    }

    let manifest = json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
        "config": {
            "mediaType": "application/vnd.docker.container.image.v1+json",
            "digest": format!("sha256:{config_hex}"),
            "size": config_len,
        },
        "layers": [
            {
                "mediaType": "application/vnd.ollama.image.model",
                "digest": digest,
                "size": size,
            }
        ],
    })
    .to_string();
    let manifest_digest = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(manifest.as_bytes()))
    };
    let mut resp = Response::new(Body::from(manifest));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.docker.distribution.manifest.v2+json"),
    );
    h.insert(
        "Docker-Content-Digest",
        HeaderValue::from_str(&format!("sha256:{manifest_digest}")).unwrap(),
    );
    resp
}

/// `GET /v2/{name}/blobs/sha256:{digest}` — blob stream.
async fn blob(
    State(state): State<Arc<ApiState>>,
    Path((_org, _name, digest)): Path<(String, String, String)>,
    headers: axum::http::HeaderMap,
) -> Response<Body> {
    let Some(hex) = digest.strip_prefix("sha256:") else {
        return not_found("unexpected digest format");
    };
    if !cf_storage::store::valid_blob_id(hex) || hex.len() != 64 {
        return not_found("invalid digest");
    }
    // A generated config blob?
    let cfg = state.configs.lock().ok().and_then(|m| m.get(hex).cloned());
    if let Some(cfg) = cfg {
        let mut resp = Response::new(Body::from(cfg.clone()));
        let h = resp.headers_mut();
        h.insert(CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
        h.insert(CONTENT_LENGTH, HeaderValue::from(cfg.len()));
        h.insert("Docker-Content-Digest", HeaderValue::from_str(&format!("sha256:{hex}")).unwrap());
        return resp;
    }
    let reader = match state.store.blob_open(hex).await {
        Ok(Some(rd)) => rd,
        Ok(None) => return not_found(&format!("blob not found: {hex}")),
        Err(e) => return error_response(&anyhow::anyhow!(e)),
    };
    let size = reader.len();
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (start, end, partial) = match cf_storage::parse_range(range, size) {
        cf_storage::RangeReq::Full => (0, size.saturating_sub(1), false),
        cf_storage::RangeReq::Partial(s, e) => (s, e, true),
        cf_storage::RangeReq::Unsatisfiable => {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            resp.headers_mut().insert(
                header::CONTENT_RANGE,
                HeaderValue::from_str(&format!("bytes */{size}")).unwrap(),
            );
            return resp;
        }
    };
    let length = if size == 0 { 0 } else { end - start + 1 };
    let stream = match reader.into_stream(start, length).await {
        Ok(s) => s,
        Err(e) => return error_response(&anyhow::anyhow!(e)),
    };
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = if partial { StatusCode::PARTIAL_CONTENT } else { StatusCode::OK };
    let h = resp.headers_mut();
    h.insert(CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(CONTENT_LENGTH, HeaderValue::from(length));
    if partial {
        h.insert(header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")).unwrap());
    }
    h.insert(ETAG, HeaderValue::from_str(&format!("\"sha256:{hex}\"")).unwrap());
    h.insert("Docker-Content-Digest", HeaderValue::from_str(&format!("sha256:{hex}")).unwrap());
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    resp
}

fn not_found(msg: &str) -> Response<Body> {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    (StatusCode::NOT_FOUND, h, json!({ "errors": [{ "code": "MANIFEST_UNKNOWN", "message": msg }] }).to_string()).into_response()
}

fn error_response(e: &anyhow::Error) -> Response<Body> {
    let mut h = HeaderMap::new();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    (StatusCode::INTERNAL_SERVER_ERROR, h, json!({ "errors": [{ "code": "UNKNOWN", "message": e.to_string() }] }).to_string()).into_response()
}
