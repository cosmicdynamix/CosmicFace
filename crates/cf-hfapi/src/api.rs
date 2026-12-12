//! `/api/...` endpoints: repo info, tree, whoami.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Json;
use axum::Router;
use serde_json::{json, Value};

use cf_core::model::RepoKind;
use cf_core::Catalog;
use cf_jobs::EventBus;
use cf_storage::BlobStore;

use crate::resolve::resolve_router;

/// Carries the API state.
pub struct ApiState {
    pub catalog: Arc<Catalog>,
    pub store: Arc<dyn BlobStore>,
    pub events: Arc<EventBus>,
    pub queue: Arc<cf_jobs::Queue>,
    /// Client token check (open to everyone when enforcement is off).
    pub auth: Arc<cf_auth::Auth>,
}

pub fn router(state: Arc<ApiState>) -> Router {
    Router::new()
        .route("/api/whoami-v2", get(whoami))
        // Single wildcard-free route: /api/{kind}/{repo} (in axum 0.8 `{*repo}`
        // captures the sub-path and clashes with other routes; match repo_info separately).
        .route("/api/models/{org}/{name}", get(repo_info_model))
        .route("/api/datasets/{org}/{name}", get(repo_info_dataset))
        .route("/api/models/{org}/{name}/revision/{rev}", get(revision_model))
        .route("/api/datasets/{org}/{name}/revision/{rev}", get(revision_dataset))
        .route("/api/models/{org}/{name}/tree/{rev}", get(tree_model))
        .route("/api/datasets/{org}/{name}/tree/{rev}", get(tree_dataset))
        .route("/api/models/{org}/{name}/tree/{rev}/{*path}", get(tree_model_path))
        .route("/api/datasets/{org}/{name}/tree/{rev}/{*path}", get(tree_dataset_path))
        .merge(resolve_router(state.clone()))
        .layer(axum::middleware::from_fn_with_state(state.clone(), require_token))
        .with_state(state)
}

/// Client token check. Requires a valid Bearer token when the access mode is
/// `lan`/`all`; in `lan` mode only requests from the internet (non-LAN client IP).
///
/// The real client IP is resolved via [`cf_auth::net::client_ip`]: XFF is only
/// consulted when the TCP peer address is in a trusted proxy range
/// (`COSMICFACE_TRUSTED_PROXIES`); if there is no peer address (ConnectInfo not
/// attached) the client is not considered LAN.
async fn require_token(
    State(state): State<Arc<ApiState>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    // `/api/whoami-v2`: huggingface_hub learns the login state from here; it must
    // answer even without a token, otherwise the client assumes the user is
    // "not logged in" and warns them.
    if req.uri().path() == "/api/whoami-v2" {
        return next.run(req).await;
    }
    let peer = req
        .extensions()
        .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0);
    let client_ip = cf_auth::net::client_ip(peer, req.headers());
    if state.auth.check_client_ip(req.headers(), client_ip).await {
        return next.run(req).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::WWW_AUTHENTICATE, "Bearer realm=\"CosmicFace\""),
        ],
        json!({ "error": "invalid or missing API token" }).to_string(),
    )
        .into_response()
}

async fn whoami(State(_state): State<Arc<ApiState>>) -> impl IntoResponse {
    // Clients sending a token (huggingface_hub) look at this endpoint.
    // A fake "anonymous user" answer: gated repo requests get a 401 and behave correctly.
    Json(json!({
        "name": "__cosmicface_anonymous__",
        "fullname": "CosmicFace",
        "email": "anonymous@cosmicface.invalid",
        "emailVerified": false,
        "isPro": false,
        "isHf": false,
        "isHfAdmin": false,
        "isMod": false,
        "isUserFollowing": false,
        "plan": null,
        "avatarUrl": null,
        "orgs": [],
        "spaces": [],
    }))
}

async fn repo_info_model(State(state): State<Arc<ApiState>>, Path((org, name)): Path<(String, String)>) -> Response {
    repo_info(state, RepoKind::Model, &format!("{org}/{name}"), None).await
}

async fn repo_info_dataset(State(state): State<Arc<ApiState>>, Path((org, name)): Path<(String, String)>) -> Response {
    repo_info(state, RepoKind::Dataset, &format!("{org}/{name}"), None).await
}

async fn revision_model(
    State(state): State<Arc<ApiState>>,
    Path((org, name, rev)): Path<(String, String, String)>,
) -> Response {
    repo_info(state, RepoKind::Model, &format!("{org}/{name}"), Some(&rev)).await
}

async fn revision_dataset(
    State(state): State<Arc<ApiState>>,
    Path((org, name, rev)): Path<(String, String, String)>,
) -> Response {
    repo_info(state, RepoKind::Dataset, &format!("{org}/{name}"), Some(&rev)).await
}

/// Does the revision name ("main" or a full sha) match the repo's revision?
fn rev_matches(rev: &str, sha: &str) -> bool {
    cf_core::util::valid_rev(rev)
        && (rev == "main" || rev == sha || (rev.len() >= 7 && sha.starts_with(rev)))
}

/// Repo info. Based on the upstream response, but `siblings` is REBUILT from files
/// actually present in the store only: `snapshot_download` requests every file in
/// siblings; listing files that are not mirrored makes the whole download fail with 404s.
async fn repo_info(state: Arc<ApiState>, kind: RepoKind, repo: &str, rev: Option<&str>) -> Response {
    let id = format!("{}/{}", kind.as_str(), repo);
    let r = match state.catalog.get_repo(&id).await {
        Ok(Some(r)) => r,
        Ok(None) => return hf_error("RepoNotFound", "Repository not found"),
        Err(e) => {
            tracing::warn!(?e, "repo_info error");
            return internal();
        }
    };
    // Hidden repos are invisible to clients ("Hide" from the dashboard).
    if state.catalog.get_extra(&id).await.map(|x| x.hidden).unwrap_or(false) {
        return hf_error("RepoNotFound", "Repository not found");
    }
    let sha = r.revision.clone().unwrap_or_else(|| "main".to_string());
    if let Some(rev) = rev {
        if !rev_matches(rev, &sha) {
            return hf_error("RevisionNotFound", &format!("Invalid rev id: {rev}"));
        }
    }
    let files = match stored_files(&state, &id).await {
        Ok(f) => f,
        Err(_) => return internal(),
    };
    let mut v = r
        .info_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({ "id": repo, "modelId": repo }));
    v["sha"] = json!(sha);
    v["siblings"] = Value::Array(
        files
            .iter()
            .map(|f| {
                let mut e = json!({
                    "rfilename": f.path,
                    "size": f.size,
                    "blobId": f.etag.clone().unwrap_or_else(|| f.blob_sha.clone()),
                });
                if f.is_lfs {
                    e["lfs"] = json!({ "sha256": f.blob_sha, "size": f.size, "pointerSize": 134 });
                }
                e
            })
            .collect(),
    );
    v["usedStorage"] = json!(files.iter().map(|f| f.size).sum::<u64>());
    Json(v).into_response()
}

/// Files listed in the catalog whose blob exists on disk.
async fn stored_files(state: &ApiState, id: &str) -> anyhow::Result<Vec<cf_core::model::File>> {
    Ok(state.catalog.list_files(id).await?.into_iter().filter(|f| f.stored).collect())
}

async fn tree_model(
    State(state): State<Arc<ApiState>>,
    Path((org, name, rev)): Path<(String, String, String)>,
    Query(q): Query<TreeQuery>,
) -> Response {
    tree(state, RepoKind::Model, &format!("{org}/{name}"), &rev, "", &q).await
}

async fn tree_dataset(
    State(state): State<Arc<ApiState>>,
    Path((org, name, rev)): Path<(String, String, String)>,
    Query(q): Query<TreeQuery>,
) -> Response {
    tree(state, RepoKind::Dataset, &format!("{org}/{name}"), &rev, "", &q).await
}

async fn tree_model_path(
    State(state): State<Arc<ApiState>>,
    Path((org, name, rev, path)): Path<(String, String, String, String)>,
    Query(q): Query<TreeQuery>,
) -> Response {
    tree(state, RepoKind::Model, &format!("{org}/{name}"), &rev, &path, &q).await
}

async fn tree_dataset_path(
    State(state): State<Arc<ApiState>>,
    Path((org, name, rev, path)): Path<(String, String, String, String)>,
    Query(q): Query<TreeQuery>,
) -> Response {
    tree(state, RepoKind::Dataset, &format!("{org}/{name}"), &rev, &path, &q).await
}

#[derive(Debug, serde::Deserialize)]
pub struct TreeQuery {
    #[serde(default)]
    pub recursive: Option<String>,
}

/// `list_repo_tree` compatible: files under `dir` (+ sub-folders when not
/// recursive, `"type":"directory"`). Only files present in the store are listed.
async fn tree(state: Arc<ApiState>, kind: RepoKind, repo: &str, rev: &str, dir: &str, q: &TreeQuery) -> Response {
    let id = format!("{}/{}", kind.as_str(), repo);
    let r = match state.catalog.get_repo(&id).await {
        Ok(Some(r)) => r,
        Ok(None) => return hf_error("RepoNotFound", "Repository not found"),
        Err(_) => return internal(),
    };
    let sha = r.revision.unwrap_or_else(|| "main".to_string());
    if !rev_matches(rev, &sha) {
        return hf_error("RevisionNotFound", &format!("Invalid rev id: {rev}"));
    }
    let rec = matches!(q.recursive.as_deref(), Some("true" | "1" | "True"));
    let dir = dir.trim_matches('/');
    if cf_core::util::clean_rel(if dir.is_empty() { "." } else { dir }).is_none() && !dir.is_empty() {
        return hf_error("EntryNotFound", "Invalid path");
    }
    let prefix = if dir.is_empty() { String::new() } else { format!("{dir}/") };
    let files = match stored_files(&state, &id).await {
        Ok(f) => f,
        Err(_) => return internal(),
    };
    let mut entries: Vec<Value> = Vec::new();
    let mut dirs = std::collections::BTreeSet::new();
    for f in &files {
        let Some(rest) = f.path.strip_prefix(&prefix) else { continue };
        match rest.split_once('/') {
            None => entries.push(tree_entry(f)),
            Some((sub, _)) if !rec => {
                dirs.insert(format!("{prefix}{sub}"));
            }
            Some(_) => {
                // Recursive: also report the intermediate folders (huggingface_hub expects this).
                let parts: Vec<&str> = rest.split('/').collect();
                for i in 1..parts.len() {
                    dirs.insert(format!("{prefix}{}", parts[..i].join("/")));
                }
                entries.push(tree_entry(f));
            }
        }
    }
    if entries.is_empty() && dirs.is_empty() && !dir.is_empty() {
        return hf_error("EntryNotFound", &format!("{dir} does not exist on \"{rev}\""));
    }
    let mut out: Vec<Value> = dirs
        .into_iter()
        .map(|d| json!({ "type": "directory", "oid": "0000000000000000000000000000000000000000", "size": 0, "path": d }))
        .collect();
    out.extend(entries);
    Json(Value::Array(out)).into_response()
}

fn tree_entry(f: &cf_core::model::File) -> Value {
    json!({
        "type": "file",
        "oid": f.etag.clone().unwrap_or_else(|| f.blob_sha.clone()),
        "size": f.size,
        "path": f.path,
        "lfs": if f.is_lfs { json!({ "oid": f.blob_sha, "size": f.size, "pointerSize": 134 }) } else { Value::Null },
    })
}

/// huggingface_hub's error mapping looks at the `X-Error-Code` header
/// (RepoNotFound / RevisionNotFound / EntryNotFound → the corresponding exception).
pub(crate) fn hf_error(code: &'static str, msg: &str) -> Response {
    let mut resp = (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "application/json")],
        json!({ "error": msg }).to_string(),
    )
        .into_response();
    resp.headers_mut().insert("X-Error-Code", header::HeaderValue::from_static(code));
    if let Ok(v) = header::HeaderValue::from_str(&msg.replace(['\r', '\n'], " ")) {
        resp.headers_mut().insert("X-Error-Message", v);
    }
    resp
}

fn internal() -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(header::CONTENT_TYPE, "application/json")],
        json!({ "error": "Internal Server Error" }).to_string(),
    )
        .into_response()
}
