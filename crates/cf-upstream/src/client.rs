//! HF API client: repo info, tree listing, resolve URLs, gate/404 classification.

use anyhow::{Context, Result};
use serde_json::Value;

use cf_core::model::{FileRow, RepoKind};

/// `resolve` URL components.
#[derive(Debug, Clone)]
pub struct ResolveInfo {
    /// Full resolve URL (redirects with 302 if LFS; the client follows the redirect).
    pub url: String,
    /// LFS sha256 (hex); None if not LFS.
    pub lfs_oid: Option<String>,
    /// Size in bytes.
    pub size: u64,
    /// ETag: `"sha256"` if LFS, otherwise the git sha1 (not weak).
    pub etag: String,
    /// Xet hash (informational).
    pub xet_hash: Option<String>,
    /// Actual commit sha (after redirect).
    pub commit: Option<String>,
}

/// Upstream client.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    endpoint: String,
    token: Option<String>,
}

/// Total time limit for JSON API calls (repo info, tree, HEAD).
const API_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

impl Client {
    pub fn new(endpoint: &str, token: Option<String>, proxy: Option<&str>, user_agent: &str) -> Result<Self> {
        let mut builder = reqwest::Client::builder()
            .user_agent(user_agent)
            .connect_timeout(std::time::Duration::from_secs(15))
            // NOTE: `.timeout()` is NOT set on the client as a whole — it covers the total
            // time including the body stream and would cut long downloads at ~60 s. API calls
            // take `API_TIMEOUT`; the download stream applies its own idle timeout (download.rs).
            .tcp_keepalive(std::time::Duration::from_secs(30))
            .redirect(reqwest::redirect::Policy::limited(10))
            .https_only(false);
        if let Some(proxy) = proxy {
            if proxy.starts_with("http") || proxy.starts_with("socks") {
                let p = reqwest::Proxy::all(proxy)?;
                builder = builder.proxy(p);
            }
        }
        let http = builder.build()?;
        Ok(Self {
            http,
            endpoint: endpoint.trim_end_matches('/').to_string(),
            token: token.filter(|t| !t.trim().is_empty()),
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.token {
            Some(t) if !t.trim().is_empty() => req.bearer_auth(t),
            _ => req,
        }
    }

    /// Error class: gate (token needed), not found, rate limit, network.
    fn classify(&self, status: reqwest::StatusCode, body: &str) -> UpstreamError {
        let code = body
            .get(..200)
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
            .unwrap_or_default();
        match status.as_u16() {
            401 | 403 => UpstreamError::Gated(code),
            404 => UpstreamError::NotFound,
            429 => UpstreamError::RateLimited,
            _ => UpstreamError::Http { status: status.as_u16(), body: code },
        }
    }

    /// `GET /api/{models|datasets}/{repo}` — repo bilgisi.
    pub async fn repo_info(&self, kind: RepoKind, repo: &str) -> Result<Value> {
        let url = format!("{}/api/{}/{}", self.endpoint, kind.url_segment(), repo);
        let resp = self.auth(self.http.get(&url).timeout(API_TIMEOUT)).send().await.context("repo_info request")?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(self.classify(status, &body).into());
        }
        Ok(serde_json::from_str(&body)?)
    }

    /// `GET /api/{models|datasets}/{repo}/tree/{rev}[?recursive=true]` — dosya listesi.
    pub async fn tree(&self, kind: RepoKind, repo: &str, revision: &str, recursive: bool) -> Result<Vec<FileRow>> {
        let mut url = format!(
            "{}/api/{}/{}/tree/{}",
            self.endpoint,
            kind.url_segment(),
            repo,
            revision
        );
        if recursive {
            url.push_str("?recursive=true");
        }
        let resp = self.auth(self.http.get(&url).timeout(API_TIMEOUT)).send().await.context("tree request")?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(self.classify(status, &body).into());
        }
        let v: Vec<Value> = serde_json::from_str(&body)?;
        Ok(v.iter().filter_map(tree_entry_to_file).collect())
    }

    /// Resolves the commit sha for a branch/name (`/api/{kind}/{repo}/revision/{rev}`).
    pub async fn resolve_revision(&self, kind: RepoKind, repo: &str, _rev: &str) -> Result<String> {
        let info = self.repo_info(kind, repo).await?;
        let sha = info
            .get("sha")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .context("no repo_info.sha")?;
        Ok(sha)
    }

    /// Builds the resolve URL and resolves the meta.
    ///
    /// Plain HEAD first; on 404/redirect/missing meta it retries with GET+Range(0-0)
    /// (Xet bridges sometimes reject HEAD; a Range GET returns 206 + Content-Range).
    pub async fn resolve_head(&self, _kind: RepoKind, repo: &str, revision: &str, path: &str) -> Result<ResolveInfo> {
        // IMPORTANT: the resolve URL has NO `models/` PREFIX (hf.co/{repo}/resolve/...).
        // `models/.../resolve/...` returns 404 on HF (verified).
        let url = format!("{}/{}/resolve/{}", self.endpoint, repo, revision);
        let url = format!("{url}/{}", urlencoding::encode(path));

        // 1) HEAD dene.
        let resp = self
            .auth(self.http.head(&url).timeout(API_TIMEOUT))
            .send()
            .await
            .context("resolve HEAD request")?;
        let status = resp.status();
        let mut headers = resp.headers().clone();
        let mut size = headers
            .get(reqwest::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut etag = headers
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim_matches('"').to_string())
            .unwrap_or_default();
        let mut lfs_oid = headers
            .get("x-linked-etag")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim_matches('"').to_string())
            .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
        let mut commit = headers
            .get("x-repo-commit")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        // 2) HEAD failed/missing → GET+Range(0-0) fallback.
        let need_fallback = !status.is_success()
            || status.is_redirection()
            || size == 0
            || lfs_oid.is_none();
        if need_fallback {
            let r2 = self
                .auth(self.http.get(&url).timeout(API_TIMEOUT).header(reqwest::header::RANGE, "bytes=0-0"))
                .send()
                .await
                .context("resolve GET (range) request")?;
            let s2 = r2.status();
            if !s2.is_success() && s2 != reqwest::StatusCode::PARTIAL_CONTENT {
                anyhow::bail!("resolve {}: {}", s2.as_u16(), s2);
            }
            let h2 = r2.headers();
            // Content-Range: "bytes 0-0/<total>"
            if let Some(cr) = h2.get(reqwest::header::CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
                if let Some(total) = cr.rsplit('/').next().and_then(|t| t.trim().parse().ok()) {
                    size = total;
                }
            }
            if size == 0 {
                size = h2
                    .get(reqwest::header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(0);
            }
            if etag.is_empty() {
                etag = h2
                    .get(reqwest::header::ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim_matches('"').to_string())
                    .unwrap_or_default();
            }
            if lfs_oid.is_none() {
                lfs_oid = h2
                    .get("x-linked-etag")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.trim_matches('"').to_string())
                    .filter(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()));
            }
            if commit.is_none() {
                commit = h2
                    .get("x-repo-commit")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string);
            }
            headers = h2.clone();
        }

        Ok(ResolveInfo {
            url,
            lfs_oid,
            size,
            etag,
            xet_hash: headers
                .get("x-xet-hash")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string),
            commit,
        })
    }

    /// Starts a file stream with GET (redirects are followed).
    pub async fn get_stream(&self, url: &str, range: Option<(u64, u64)>) -> Result<reqwest::Response> {
        let mut req = self.http.get(url);
        if let Some((s, e)) = range {
            req = req.header(reqwest::header::RANGE, format!("bytes={s}-{e}"));
        }
        let resp = self.auth(req).send().await?;
        if !resp.status().is_success() && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
            let status = resp.status();
            anyhow::bail!("download request failed: {status}");
        }
        Ok(resp)
    }
}

/// Upstream error.
#[derive(Debug, thiserror::Error)]
pub enum UpstreamError {
    #[error("repo gated or unauthorized (HF_TOKEN required): {0}")]
    Gated(String),
    #[error("repo/file not found (404)")]
    NotFound,
    #[error("rate limited (429); please try again later")]
    RateLimited,
    #[error("HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

fn tree_entry_to_file(v: &Value) -> Option<FileRow> {
    let path = v.get("path")?.as_str()?.to_string();
    let size = v.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
    let is_dir = v.get("type").and_then(|t| t.as_str()) == Some("directory");
    if is_dir {
        return None;
    }
    // `"lfs": null` may also come: count as LFS only if it is an object.
    let lfs = v.get("lfs").filter(|l| l.is_object());
    let (blob_sha, etag, is_lfs, size) = match lfs {
        Some(l) => {
            let oid = l.get("oid")?.as_str()?.to_string();
            let lsize = l.get("size").and_then(|s| s.as_u64()).unwrap_or(size);
            (oid.clone(), oid, true, lsize)
        }
        None => {
            let oid = v.get("oid")?.as_str()?.to_string();
            (oid.clone(), oid, false, size)
        }
    };
    Some(FileRow { path, size, blob_sha, etag, is_lfs })
}
