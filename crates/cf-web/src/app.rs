//! Web app: router + page handlers + dashboard JSON API.

use std::sync::Arc;

use axum::extract::{Extension, Path, Query, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
// Needed for the `.and(...)` compression predicate chain.
use tower_http::compression::predicate::Predicate as _;

use cf_core::model::{JobStatus, RepoKind};
use cf_jobs::EventBus;
use cf_storage::BlobStore;

use crate::i18n::{t, Lang, Msg};
use crate::{assets, pages};

/// TCP peer address (the real connection source).
///
/// Filled by the `into_make_service_with_connect_info::<SocketAddr>()` call in
/// `main.rs`; otherwise `None` — the client is not treated as LAN and
/// `X-Forwarded-For` is not trusted (fail-closed; see `cf_auth::net`).
#[derive(Debug, Clone, Copy)]
pub struct PeerAddr(pub Option<std::net::SocketAddr>);

impl<S: Send + Sync + 'static> axum::extract::FromRequestParts<S> for PeerAddr {
    type Rejection = std::convert::Infallible;
    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _: &S,
    ) -> Result<Self, Self::Rejection> {
        Ok(PeerAddr(
            parts
                .extensions
                .get::<axum::extract::connect_info::ConnectInfo<std::net::SocketAddr>>()
                .map(|c| c.0),
        ))
    }
}

/// Did the request come from the LAN (XFF is only resolved behind a trusted proxy).
fn is_lan_request(PeerAddr(peer): PeerAddr, headers: &axum::http::HeaderMap) -> bool {
    cf_auth::net::client_ip(peer, headers).is_some_and(cf_auth::net::is_lan)
}

/// Should the session cookie be `Secure` (HTTPS heuristic + public URL).
fn cookie_secure(PeerAddr(peer): PeerAddr, headers: &axum::http::HeaderMap) -> bool {
    cf_auth::net::cookie_secure(headers, peer)
}

/// Access to web state.
pub struct WebState {
    pub catalog: Arc<cf_core::Catalog>,
    pub store: Arc<dyn BlobStore>,
    pub events: Arc<EventBus>,
    pub queue: Arc<cf_jobs::Queue>,
    pub upstream: Arc<cf_upstream::Client>,
    pub config: Arc<cf_core::Config>,
    pub auth: Arc<cf_auth::Auth>,
    pub maint: Arc<cf_maint::Maint>,
    pub updates: Arc<cf_maint::Updater>,
}

pub fn router(state: Arc<WebState>) -> Router {
    Router::new()
        // Public routes: login page + assets.
        .route("/login", get(login_page).post(login_submit))
        .route("/setup", post(setup_submit))
        .route("/logout", post(logout))
        .route("/assets/app.css", get(assets::css))
        .route("/assets/app.js", get(assets::js))
        .route("/assets/login.js", get(assets::login_js))
        // Embedded font (the login page uses it too → no session required).
        .route("/assets/fonts/inter-latin.woff2", get(assets::font_latin))
        .route("/assets/fonts/inter-latin-ext.woff2", get(assets::font_latin_ext))
        // Container/Docker health check (no auth, only "is it up").
        .route("/health", get(health))
        .merge(protected(state.clone()))
        .layer(axum::middleware::from_fn(same_origin))
        // Compression applies ONLY to this router (dashboard/HTML/assets/JSON): the hfapi
        // resolve and ollama blob routes live in other routers, so model
        // downloads are unaffected by this layer.
        // `DefaultPredicate` already filters out SSE (`text/event-stream`), gRPC, `image/*`
        // and responses under 32 bytes; `font/` is filtered too: woff2 arrives already
        // compressed, re-compressing it would only burn CPU.
        .layer(
            tower_http::compression::CompressionLayer::new().compress_when(
                tower_http::compression::predicate::DefaultPredicate::new()
                    .and(tower_http::compression::predicate::NotForContentType::const_new("font/")),
            ),
        )
        .with_state(state)
}

/// Health check: is the process up. For Docker `HEALTHCHECK` and Coolify.
async fn health() -> Response {
    Json(json!({ "status": "ok", "version": env!("CARGO_PKG_VERSION") })).into_response()
}

/// Dashboard routes that require a session.
fn protected(state: Arc<WebState>) -> Router<Arc<WebState>> {
    Router::new()
        .route("/", get(catalog_page))
        .route("/models", get(models_page))
        .route("/models/{org}", get(maker_page))
        .route("/queue", get(queue_page))
        .route("/settings", get(settings_page))
        // Dashboard JSON API
        .route("/dash/repos", get(dash_repos))
        .route("/dash/makers", get(dash_makers))
        .route("/dash/repos/{id}", get(dash_repo_detail))
        .route("/dash/jobs", get(dash_jobs))
        .route("/dash/queue", post(dash_enqueue))
        .route("/dash/jobs/{id}/cancel", post(dash_cancel_job))
        .route("/dash/jobs/{id}/retry", post(dash_retry_job))
        .route("/dash/preview", post(dash_preview))
        .route("/dash/events", get(dash_events))
        .route("/dash/log", get(dash_log))
        .route("/dash/settings", get(dash_get_settings).post(dash_put_settings))
        .route("/dash/storage-test", post(dash_storage_test))
        // Account: everyone manages their own password and tokens.
        .route("/dash/me", get(dash_me))
        .route("/dash/account/password", post(dash_account_password))
        .route("/dash/account/tokens", get(dash_tokens).post(dash_create_token))
        .route("/dash/account/tokens/{id}/revoke", post(dash_revoke_token))
        // User management (admin only).
        .route("/dash/users", get(dash_users).post(dash_create_user))
        .route("/dash/users/{id}", post(dash_update_user))
        .route("/dash/users/{id}/delete", post(dash_delete_user))
        // Deletion
        .route("/dash/repos/{id}/delete", post(dash_delete_repo))
        .route("/dash/repos/{id}/files", axum::routing::delete(dash_delete_files))
        .route("/dash/repos/{id}/versions", get(dash_versions))
        .route("/dash/repos/{id}/versions/{rev}", axum::routing::delete(dash_delete_version))
        // Editing
        .route("/dash/repos/{id}/edit", post(dash_edit_repo))
        .route("/dash/tags", get(dash_tags))
        // Updates
        .route("/dash/updates", get(dash_updates))
        .route("/dash/updates/check", post(dash_update_check_all))
        .route("/dash/repos/{id}/update/check", post(dash_update_check))
        .route("/dash/repos/{id}/update", post(dash_update_apply))
        // Maintenance
        .route("/dash/maintenance/prune", post(dash_prune))
        .layer(axum::middleware::from_fn_with_state(state, require_auth))
}

/// Session check: without one, pages fall to `/login?next=…` and API endpoints to 401.
/// When no password is defined the dashboard is open.
async fn require_auth(
    State(state): State<Arc<WebState>>,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    // With no users at all the panel is in setup mode: only the setup/login page is
    // open, everything else redirects there (otherwise handlers would find no session owner).
    if !state.auth.enabled().await {
        if req.uri().path().starts_with("/dash/") {
            return unauthorized(req).await;
        }
        let next_url = req
            .uri()
            .path_and_query()
            .map(|p| p.as_str().to_string())
            .unwrap_or_else(|| "/".into());
        return (
            StatusCode::SEE_OTHER,
            [(header::LOCATION, format!("/login?next={}", urlencoding::encode(&next_url)))],
        )
            .into_response();
    }
    let Some(principal) = state.auth.principal(req.headers()).await else {
        return unauthorized(req).await;
    };
    // Non-admin users may only read + download.
    if needs_admin(req.method(), req.uri().path()) && !principal.is_admin() {
        let lang = Lang::from_cookie_header(req.headers().get(header::COOKIE));
        return (
            StatusCode::FORBIDDEN,
            [(header::CONTENT_TYPE, "application/json")],
            json!({ "error": t(Msg::ErrAdminOnly, lang) }).to_string(),
        )
            .into_response();
    }
    req.extensions_mut().insert(principal);
    next.run(req).await
}

/// Actions only an admin may perform (path + method).
fn needs_admin(method: &Method, path: &str) -> bool {
    if path.starts_with("/dash/users") {
        return true;
    }
    match path {
        // Settings endpoints contain sensitive info such as NAS host/user, proxy and
        // tokens: admin-only INCLUDING reads (STATUS #9).
        "/dash/settings" => true,
        "/dash/storage-test" | "/dash/maintenance/prune" => true,
        _ => {
            path.ends_with("/delete")
                || path.ends_with("/edit")
                || (path.ends_with("/files") && *method == Method::DELETE)
                || (path.contains("/versions/") && *method == Method::DELETE)
        }
    }
}

async fn unauthorized(req: axum::extract::Request) -> Response {
    let lang = Lang::from_cookie_header(req.headers().get(header::COOKIE));
    let is_api = req.uri().path().starts_with("/dash/")
        || req
            .headers()
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|a| a.contains("application/json"));
    if is_api {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::CONTENT_TYPE, "application/json")],
            json!({ "error": t(Msg::ErrSession, lang), "login": "/login" }).to_string(),
        )
            .into_response();
    }
    let next_url = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, format!("/login?next={}", urlencoding::encode(&next_url)))],
    )
        .into_response()
}

// ------------------------------------------------------------------ login

async fn login_page(
    State(state): State<Arc<WebState>>,
    peer: PeerAddr,
    headers: axum::http::HeaderMap,
    lang: Lang,
    Query(q): Query<LoginQuery>,
) -> Response {
    let enabled = state.auth.enabled().await;
    let next = safe_next(q.next.as_deref().unwrap_or("/"));
    // With no users the panel is in setup mode: the first admin is created from the LAN
    // only (remote visitors must use COSMICFACE_ADMIN_PASSWORD; STATUS #8).
    if !enabled {
        if !is_lan_request(peer, &headers) {
            return Html(pages::setup_remote(lang)).into_response();
        }
        return Html(pages::setup_with_err(Some(&next), q.err.as_deref() == Some("2"), lang)).into_response();
    }
    Html(pages::login(true, Some(&next), q.err.is_some(), lang)).into_response()
}

#[derive(Debug, serde::Deserialize)]
pub struct SetupForm {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub next: String,
}

/// Creates the first admin. Works only from the LAN and only while there are no users;
/// the insert is atomic (`create_user_if_absent`): two concurrent first-time setups
/// produce a single admin.
async fn setup_submit(
    State(state): State<Arc<WebState>>,
    peer: PeerAddr,
    headers: axum::http::HeaderMap,
    lang: Lang,
    axum::Form(form): axum::Form<SetupForm>,
) -> Response {
    // No setup over the internet: set up via COSMICFACE_ADMIN_PASSWORD instead (STATUS #8).
    if !is_lan_request(peer, &headers) {
        return (StatusCode::FORBIDDEN, Html(pages::setup_remote(lang))).into_response();
    }
    let username = form.username.trim().to_lowercase();
    if login_limiter().blocked(&username) {
        return redirect_err("/login?err=1");
    }
    if !valid_username(&username) {
        return redirect_err("/login?err=2");
    }
    let Ok(hash) = cf_auth::Auth::hash_password_async(&form.password).await else {
        login_limiter().fail(&username);
        return redirect_err("/login?err=1");
    };
    // Atomic conditional insert: returns None if the table is already populated (someone else set up first).
    let user = match state
        .catalog
        .create_user_if_absent(&username, &hash, cf_core::model::Role::Admin)
        .await
    {
        Ok(Some(id)) => match state.catalog.get_user(id).await {
            Ok(Some(u)) => u,
            _ => return redirect_err("/login?err=1"),
        },
        Ok(None) => {
            tracing::info!("first-setup race: user table already populated");
            return (StatusCode::SEE_OTHER, [(header::LOCATION, "/login".to_string())]).into_response();
        }
        Err(e) => {
            tracing::warn!("failed to create admin: {e:#}");
            return redirect_err("/login?err=1");
        }
    };
    login_limiter().reset(&username);
    with_session(
        StatusCode::SEE_OTHER,
        safe_next(&form.next),
        Some(state.auth.issue_cookie(&user)),
        cookie_secure(peer, &headers),
    )
}

/// Username rules: 3–32 characters, lowercase letters/digits/`._-`.
fn valid_username(u: &str) -> bool {
    (3..=32).contains(&u.len())
        && u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
        && !u.starts_with('.')
}

fn redirect_err(loc: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, loc.to_string())]).into_response()
}

/// 303 + (optionally) the session cookie (`secure`: adds `; Secure` in an HTTPS context).
fn with_session(status: StatusCode, loc: String, cookie: Option<String>, secure: bool) -> Response {
    let mut resp = (status, [(header::LOCATION, loc)]).into_response();
    if let Some(c) = cookie {
        if let Ok(v) = header::HeaderValue::from_str(&cf_auth::set_cookie_secure(&c, secure)) {
            resp.headers_mut().insert(header::SET_COOKIE, v);
        }
    }
    resp
}

/// Path where the configuration is written: the uploaded file, else a user directory.
pub(crate) fn config_write_path() -> std::path::PathBuf {
    // In Docker/Coolify the config path may come from ENV; writes should go there too.
    if let Some(p) = std::env::var_os("COSMICFACE_CONFIG").map(std::path::PathBuf::from) {
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    cf_core::Config::default_paths()
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            cf_core::Config::default_paths()
                .into_iter()
                .next()
                .unwrap_or_else(|| std::path::PathBuf::from(cf_core::config::CONFIG_FILE))
        })
}

#[derive(Debug, serde::Deserialize)]
pub struct PasswordReq {
    pub current: String,
    pub new: String,
}

/// A user changing their own password.
async fn dash_account_password(
    State(state): State<Arc<WebState>>,
    Extension(p): Extension<cf_auth::Principal>,
    peer: PeerAddr,
    headers: axum::http::HeaderMap,
    lang: Lang,
    Json(req): Json<PasswordReq>,
) -> Response {
    if !state.auth.check_password(p.user_id, &req.current).await {
        return bad_request(t(Msg::ErrWrongPassword, lang));
    }
    let hash = match cf_auth::Auth::hash_password_async(&req.new).await {
        Ok(h) => h,
        Err(e) => return bad_request(&e.to_string()),
    };
    if let Err(e) = state.catalog.update_user(p.user_id, Some(&hash), None, None).await {
        return internal(&e.into());
    }
    // The cookie was signed with the old digest; without refreshing it with the new one it would drop on the next request.
    let mut resp = Json(json!({ "ok": true })).into_response();
    if let Ok(Some(user)) = state.catalog.get_user(p.user_id).await {
        let cookie = cf_auth::set_cookie_secure(&state.auth.issue_cookie(&user), cookie_secure(peer, &headers));
        if let Ok(v) = header::HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(header::SET_COOKIE, v);
        }
    }
    resp
}

/// Session info (for the panel toolbar / conditional sections).
async fn dash_me(p: Option<Extension<cf_auth::Principal>>, lang: Lang) -> Response {
    match p {
        Some(Extension(p)) => Json(p.to_json()).into_response(),
        None => (
            StatusCode::UNAUTHORIZED,
            [(header::CONTENT_TYPE, "application/json")],
            json!({ "error": t(Msg::ErrSession, lang), "login": "/login" }).to_string(),
        )
            .into_response(),
    }
}

// ------------------------------------------------------------------ API tokens

#[derive(Debug, serde::Deserialize)]
pub struct TokenReq {
    pub name: String,
    /// Validity in days; 0/empty = no expiry.
    #[serde(default)]
    pub days: Option<i64>,
}

async fn dash_tokens(
    State(state): State<Arc<WebState>>,
    Extension(p): Extension<cf_auth::Principal>,
) -> Response {
    match state.catalog.list_tokens(p.user_id).await {
        Ok(list) => Json(json!({ "tokens": list })).into_response(),
        Err(e) => internal(&e.into()),
    }
}

/// Creates a new token; the plain token is visible only in this response.
async fn dash_create_token(
    State(state): State<Arc<WebState>>,
    Extension(p): Extension<cf_auth::Principal>,
    lang: Lang,
    Json(req): Json<TokenReq>,
) -> Response {
    let name = req.name.trim();
    if name.is_empty() || name.len() > 40 {
        return bad_request(t(Msg::ErrTokenName, lang));
    }
    let (plain, hash, prefix) = match cf_auth::Auth::generate_token() {
        Ok(v) => v,
        Err(e) => return internal(&e),
    };
    let expires_at = req
        .days
        .filter(|d| *d > 0)
        .map(|d| chrono::Utc::now().timestamp() + d * 86400);
    match state
        .catalog
        .create_token(p.user_id, name, &hash, &prefix, expires_at)
        .await
    {
        Ok(id) => Json(json!({ "ok": true, "id": id, "token": plain, "prefix": prefix })).into_response(),
        Err(e) => internal(&e.into()),
    }
}

async fn dash_revoke_token(
    State(state): State<Arc<WebState>>,
    Extension(p): Extension<cf_auth::Principal>,
    Path(id): Path<i64>,
) -> Response {
    match state.catalog.revoke_token(p.user_id, id).await {
        Ok(true) => Json(json!({ "ok": true })).into_response(),
        Ok(false) => not_found(),
        Err(e) => internal(&e.into()),
    }
}

// ------------------------------------------------------------------ users (admin)

async fn dash_users(State(state): State<Arc<WebState>>) -> Response {
    match state.catalog.list_users().await {
        Ok(users) => Json(json!({ "users": users })).into_response(),
        Err(e) => internal(&e.into()),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct NewUserReq {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub role: Option<String>,
}

async fn dash_create_user(
    State(state): State<Arc<WebState>>,
    lang: Lang,
    Json(req): Json<NewUserReq>,
) -> Response {
    let username = req.username.trim().to_lowercase();
    if !valid_username(&username) {
        return bad_request(t(Msg::ErrUserRule, lang));
    }
    let role = match req.role.as_deref() {
        Some("admin") => cf_core::model::Role::Admin,
        _ => cf_core::model::Role::User,
    };
    let Ok(hash) = cf_auth::Auth::hash_password_async(&req.password).await else {
        return bad_request(t(Msg::ErrPassShort, lang));
    };
    match state.catalog.create_user(&username, &hash, role).await {
        Ok(id) => Json(json!({ "ok": true, "id": id })).into_response(),
        Err(e) if e.to_string().contains("UNIQUE") => bad_request(t(Msg::ErrUserExists, lang)),
        Err(e) => internal(&e.into()),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct UpdateUserReq {
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub disabled: Option<bool>,
}

async fn dash_update_user(
    State(state): State<Arc<WebState>>,
    Extension(p): Extension<cf_auth::Principal>,
    Path(id): Path<i64>,
    lang: Lang,
    Json(req): Json<UpdateUserReq>,
) -> Response {
    let target = match state.catalog.get_user(id).await {
        Ok(Some(u)) => u,
        _ => return not_found(),
    };
    // Demoting your own admin role could lock you out as the last admin.
    let demoting = target.role.is_admin() && req.role.as_deref() == Some("user");
    let disabling = target.role.is_admin() && req.disabled == Some(true);
    if (demoting || disabling) && state.catalog.count_admins().await.unwrap_or(0) <= 1 {
        return bad_request(t(Msg::ErrLastAdminRemove, lang));
    }
    if id == p.user_id && req.disabled == Some(true) {
        return bad_request(t(Msg::ErrSelfDisable, lang));
    }
    let hash = match req.password.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(pw) => match cf_auth::Auth::hash_password_async(pw).await {
            Ok(h) => Some(h),
            Err(e) => return bad_request(&e.to_string()),
        },
        None => None,
    };
    let role = req.role.as_deref().map(cf_core::model::Role::from_str);
    if let Err(e) = state.catalog.update_user(id, hash.as_deref(), role, req.disabled).await {
        return internal(&e.into());
    }
    Json(json!({ "ok": true })).into_response()
}

async fn dash_delete_user(
    State(state): State<Arc<WebState>>,
    Extension(p): Extension<cf_auth::Principal>,
    Path(id): Path<i64>,
    lang: Lang,
) -> Response {
    if id == p.user_id {
        return bad_request(t(Msg::ErrSelfDelete, lang));
    }
    let target = match state.catalog.get_user(id).await {
        Ok(Some(u)) => u,
        _ => return not_found(),
    };
    if target.role.is_admin() && state.catalog.count_admins().await.unwrap_or(0) <= 1 {
        return bad_request(t(Msg::ErrLastAdminDelete, lang));
    }
    match state.catalog.delete_user(id).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => internal(&e.into()),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct LoginQuery {
    pub next: Option<String>,
    pub err: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
pub struct LoginForm {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub next: String,
}

async fn login_submit(
    State(state): State<Arc<WebState>>,
    peer: PeerAddr,
    headers: axum::http::HeaderMap,
    axum::Form(form): axum::Form<LoginForm>,
) -> Response {
    let key = form.username.trim().to_lowercase();
    let rate = login_limiter();
    if rate.blocked(&key) {
        return redirect_err("/login?err=1");
    }
    let Some(user) = state.auth.login(&form.username, &form.password).await else {
        rate.fail(&key);
        let next = safe_next(&form.next);
        return redirect_err(&format!("/login?err=1&next={}", urlencoding::encode(&next)));
    };
    rate.reset(&key);
    with_session(
        StatusCode::SEE_OTHER,
        safe_next(&form.next),
        Some(state.auth.issue_cookie(&user)),
        cookie_secure(peer, &headers),
    )
}

async fn logout() -> Response {
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, "/login".to_string()),
            (header::SET_COOKIE, cf_auth::clear_cookie()),
        ],
    )
        .into_response()
}

/// Open redirect protection: only site-internal paths.
fn safe_next(next: &str) -> String {
    if next.starts_with('/') && !next.starts_with("//") && !next.contains('\\') {
        next.to_string()
    } else {
        "/".to_string()
    }
}

/// Brute-force protection: a 30 s lockout **per account** after 5 failed attempts.
///
/// The counter is keyed by username: a successful login on one account cannot reset
/// the counters of other accounts (a single global counter allowed resetting it with
/// a valid account and brute-forcing the admin password without limits).
fn login_limiter() -> &'static LoginLimiter {
    use std::sync::OnceLock;
    static L: OnceLock<LoginLimiter> = OnceLock::new();
    L.get_or_init(|| LoginLimiter::new())
}

const LOGIN_MAX_FAILS: u32 = 5;
const LOGIN_LOCK: std::time::Duration = std::time::Duration::from_secs(30);
const LOGIN_FORGET: std::time::Duration = std::time::Duration::from_secs(300);

pub struct LoginLimiter {
    entries: std::sync::Mutex<std::collections::HashMap<String, (u32, std::time::Instant)>>,
}

impl LoginLimiter {
    fn new() -> Self {
        Self { entries: std::sync::Mutex::new(std::collections::HashMap::new()) }
    }
    /// Key: lowercase username.
    fn blocked(&self, key: &str) -> bool {
        let g = self.entries.lock().unwrap();
        g.get(key).is_some_and(|(n, at)| *n >= LOGIN_MAX_FAILS && at.elapsed() < LOGIN_LOCK)
    }
    fn fail(&self, key: &str) {
        let mut g = self.entries.lock().unwrap();
        // Prevent unbounded growth: lazily evict old entries.
        if g.len() > 4096 {
            g.retain(|_, (_, at)| at.elapsed() < LOGIN_FORGET);
        }
        let e = g.entry(key.to_string()).or_insert((0, std::time::Instant::now()));
        if e.1.elapsed() > LOGIN_FORGET {
            *e = (0, std::time::Instant::now());
        }
        e.0 += 1;
        e.1 = std::time::Instant::now();
    }
    /// Reset only that account's counter (successful login / successful setup).
    fn reset(&self, key: &str) {
        self.entries.lock().unwrap().remove(key);
    }
}

/// CSRF defense: state-changing requests from the browser must come from the same
/// origin only. (No CORS layer; JSON POSTs already fail preflight; this is the
/// second layer.)
///
/// Behind a proxy the Host header may not always carry the public name; that's why
/// the `COSMICFACE_PUBLIC_URL` origin is accepted too. No other widening.
async fn same_origin(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    use axum::http::Method;
    if !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS) {
        if let Some(origin) = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            let host = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
            let same = origin.split_once("://").is_some_and(|(_, h)| h.eq_ignore_ascii_case(host))
                || cf_auth::net::public_origin().is_some_and(|po| po.eq_ignore_ascii_case(origin));
            if !same {
                let lang = Lang::from_cookie_header(req.headers().get(header::COOKIE));
                return (StatusCode::FORBIDDEN, t(Msg::ErrCrossOrigin, lang)).into_response();
            }
        }
    }
    next.run(req).await
}

// ------------------------------------------------------------------ pages

async fn catalog_page(lang: Lang) -> Html<String> {
    Html(pages::catalog(lang))
}

/// All models (`/models`): same protection as the catalog (require_auth → redirects to login).
async fn models_page(lang: Lang) -> Html<String> {
    Html(pages::models(lang))
}

/// Maker page (`/models/{org}`): 404 when the org uses characters outside the HF set.
async fn maker_page(Path(org): Path<String>, lang: Lang) -> Response {
    if !cf_core::util::valid_org(&org) {
        return not_found();
    }
    Html(pages::maker(lang, &org)).into_response()
}

async fn queue_page(lang: Lang) -> Html<String> {
    Html(pages::queue(lang))
}

async fn settings_page(
    State(state): State<Arc<WebState>>,
    p: Option<Extension<cf_auth::Principal>>,
    lang: Lang,
) -> Response {
    // Nobody should reach here without a session (require_auth redirects); still,
    // send to login instead of crashing.
    let Some(Extension(p)) = p else {
        return (StatusCode::SEE_OTHER, [(header::LOCATION, "/login".to_string())]).into_response();
    };
    Html(pages::settings(&state.config, &p, lang)).into_response()
}

// ------------------------------------------------------------------ JSON API

/// Repo list: `sort` (recent|name|maker — fixed whitelist), `org` (exact, case-
/// insensitive), `page` (1-based), `per_page` (default 10, max 50), `kind`, `q`.
/// Response: `{ items, total, page, per_page, stored_bytes, free_bytes }`.
async fn dash_repos(State(state): State<Arc<WebState>>, Query(q): Query<RepoQuery>) -> Response {
    let per_page = q.per_page.unwrap_or(10).clamp(1, 50);
    let mut page = q.page.unwrap_or(1).max(1);
    let sort = cf_core::catalog::RepoSort::parse(q.sort.as_deref());
    let filter = cf_core::catalog::RepoFilter {
        kind: q.kind.as_deref(),
        q: q.q.as_deref(),
        org: q.org.as_deref(),
        sort,
        limit: per_page,
        offset: (page - 1) * per_page,
    };
    let repos = state.catalog.query_repos(&filter).await;
    let stored = state.catalog.stored_bytes().await.unwrap_or(0);
    let free = state.store.disk_free().await.ok().flatten();
    match repos {
        Ok((mut r, total)) => {
            // Clamp to the last page when outside the range (no empty grid shown).
            if r.is_empty() && total > 0 {
                let max_page = (total + per_page - 1) / per_page;
                if page > max_page {
                    page = max_page;
                    let filter = cf_core::catalog::RepoFilter {
                        offset: (page - 1) * per_page,
                        ..filter
                    };
                    match state.catalog.query_repos(&filter).await {
                        Ok((r2, _)) => r = r2,
                        Err(e) => return internal(&e),
                    }
                }
            }
            // Edit info + update badges (in a single request).
            let extras = state.catalog.all_extras().await.unwrap_or_default();
            let by_id: std::collections::HashMap<&str, &cf_core::model::RepoExtra> =
                extras.iter().map(|(id, x)| (id.as_str(), x)).collect();
            let default = cf_core::model::RepoExtra::default();
            // Downloaded versions (GGUF quant / safetensors folder) per repo: ONE query for
            // the whole page, never one per card. A catalog error must not break the list.
            let ids: Vec<String> = r.iter().map(|repo| repo.id.clone()).collect();
            let variants = state.catalog.repo_variants(&ids).await.unwrap_or_default();
            let items: Vec<Value> = r
                .iter()
                .map(|repo| {
                    let x = by_id.get(repo.id.as_str()).copied().unwrap_or(&default);
                    let update = match (&repo.revision, &x.latest_sha) {
                        (Some(a), Some(b)) => a != b,
                        (None, Some(_)) => true,
                        _ => false,
                    };
                    json!({
                        "id": repo.id, "kind": repo.kind, "repo_id": repo.repo_id,
                        "revision": repo.revision, "upstream_id": repo.upstream_id,
                        "fetched_at": repo.fetched_at, "file_count": repo.file_count,
                        "total_size": repo.total_size, "stored_count": repo.stored_count,
                        "stored_size": repo.stored_size, "active_job": repo.active_job,
                        "last_downloaded_at": repo.last_downloaded_at,
                        "extra": x, "update_available": update,
                        "variants": variants.get(repo.id.as_str()).cloned().unwrap_or_default(),
                    })
                })
                .collect();
            Json(json!({
                "items": items,
                "total": total,
                "page": page,
                "per_page": per_page,
                "stored_bytes": stored,
                "free_bytes": free,
            }))
            .into_response()
        }
        Err(e) => internal(&e),
    }
}

/// Makers (orgs): by repo count descending, ties by name (sorted server-side).
async fn dash_makers(State(state): State<Arc<WebState>>) -> Response {
    match state.catalog.list_makers().await {
        Ok(makers) => Json(json!({ "makers": makers })).into_response(),
        Err(e) => internal(&e.into()),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct RepoQuery {
    pub kind: Option<String>,
    pub q: Option<String>,
    pub org: Option<String>,
    pub sort: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

async fn dash_repo_detail(State(state): State<Arc<WebState>>, Path(id): Path<String>) -> Response {
    match state.catalog.get_repo(&id).await {
        Ok(Some(r)) => {
            let files = state.catalog.list_files(&id).await.unwrap_or_default();
            let x = state.catalog.get_extra(&id).await.unwrap_or_default();
            // Downloaded versions (GGUF quant / safetensors folder) of this repo.
            let one = vec![id.clone()];
            let variants = state.catalog.repo_variants(&one).await.unwrap_or_default();
            let update = match (&r.revision, &x.latest_sha) {
                (Some(a), Some(b)) => a != b,
                (None, Some(_)) => true,
                _ => false,
            };
            Json(json!({
                "id": r.id,
                "kind": r.kind,
                "repo_id": r.repo_id,
                "revision": r.revision,
                "file_count": r.file_count,
                "total_size": r.total_size,
                "files": files,
                "extra": x,
                "update_available": update,
                "variants": variants.get(&id).cloned().unwrap_or_default(),
            }))
            .into_response()
        }
        Ok(None) => not_found(),
        Err(e) => internal(&e),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct JobsQuery {
    /// Max number of jobs to return; default 200, clamped to 1..=5000.
    /// The Queue page asks for 5000 so every file of large models is grouped correctly.
    pub limit: Option<i64>,
}

async fn dash_jobs(State(state): State<Arc<WebState>>, Query(q): Query<JobsQuery>) -> Response {
    let limit = q.limit.unwrap_or(200).clamp(1, 5000);
    match state.catalog.list_jobs(limit).await {
        Ok(jobs) => Json(json!({ "jobs": jobs })).into_response(),
        Err(e) => internal(&e),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct EnqueueReq {
    pub url: String,
    /// File filters (glob); empty means all files.
    #[serde(default)]
    pub patterns: Vec<String>,
    /// GGUF quant selection (e.g. ["Q4_K_M", "Q8_0"]).
    #[serde(default)]
    pub quant: Vec<String>,
    /// Explicit file list (the ones checked in the preview). When set, patterns/quants are ignored.
    #[serde(default)]
    pub files: Vec<String>,
    pub kind: Option<String>,
}

/// Parses an HF link: `https://huggingface.co/{models|datasets}/{repo}[/...]`
fn parse_hf_url(url: &str) -> Option<(RepoKind, String)> {
    // Drop query/fragment; a bare `org/name` is accepted too.
    let u = url.trim();
    let u = u.split(['?', '#']).next().unwrap_or(u).trim_end_matches('/');
    let rest = ["https://", "http://", ""]
        .iter()
        .find_map(|scheme| {
            let r = u.strip_prefix(scheme)?;
            ["huggingface.co/", "www.huggingface.co/", "hf.co/"]
                .iter()
                .find_map(|host| r.strip_prefix(host))
        })
        .or_else(|| (!u.contains("://") && !u.contains('.')).then_some(u))
        .or_else(|| (!u.contains("://") && u.matches('/').count() == 1).then_some(u))?;
    // Strip the `models/`/`datasets/` prefix; repo = org/name (first two segments).
    // A subpath (e.g. `/tree/main`, `/blob/...`) is ignored: all files come from the repo.
    let (kind, rest) = if let Some(r) = rest.strip_prefix("datasets/") {
        (RepoKind::Dataset, r)
    } else {
        (RepoKind::Model, rest.strip_prefix("models/").unwrap_or(rest))
    };
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let org = parts.next()?;
    let name = parts.next()?;
    // Is there a subpath? (tree/blob/resolve) — the repo name must be org/name.
    let repo = format!("{org}/{name}");
    if !cf_core::util::valid_repo(&repo) {
        return None;
    }
    Some((kind, repo))
}

async fn dash_enqueue(State(state): State<Arc<WebState>>, lang: Lang, Json(req): Json<EnqueueReq>) -> Response {
    let Some((kind, repo)) = parse_hf_url(&req.url) else {
        return bad_request(t(Msg::ErrHfLink, lang));
    };
    let repo_id = format!("{}/{}", kind.as_str(), repo);

    // Fetch from upstream when the repo is unknown (the tree also brings the files).
    tracing::debug!(kind = kind.as_str(), repo, "upstream repo_info starting");
    let info = match state.upstream.repo_info(kind, &repo).await {
        Ok(v) => { tracing::debug!("repo_info OK"); v }
        Err(e) => {
            tracing::warn!("repo_info ERROR: {e:#}");
            return bad_request(&crate::i18n::fmt1(Msg::ErrUpstream, lang, e));
        }
    };
    let sha = info.get("sha").and_then(|v| v.as_str()).unwrap_or("main").to_string();

    // Create the repo record.
    let repo_row = cf_core::model::Repo {
        id: repo_id.clone(),
        kind,
        repo_id: repo.clone(),
        upstream_id: info.get("id").and_then(|v| v.as_str()).map(str::to_string),
        revision: Some(sha.clone()),
        card_data: info.get("cardData").cloned().map(|v| v.to_string()),
        info_json: Some(info.to_string()),
        fetched_at: chrono::Utc::now().timestamp(),
        file_count: 0,
        total_size: 0,
        stored_count: 0,
        stored_size: 0,
        active_job: None,
        last_downloaded_at: None,
    };
    if let Err(e) = state.catalog.upsert_repo(&repo_row).await {
        return internal(&e);
    }

    // Fetch the tree, filter the files.
    let files = match state.upstream.tree(kind, &repo, &sha, true).await {
        Ok(f) => f,
        Err(e) => return bad_request(&crate::i18n::fmt1(Msg::ErrTree, lang, e)),
    };
    let rows: Vec<cf_core::model::FileRow> = files
        .iter()
        .map(|f| cf_core::model::FileRow {
            path: f.path.clone(),
            size: f.size,
            blob_sha: f.blob_sha.clone(),
            etag: f.etag.clone(),
            is_lfs: f.is_lfs,
        })
        .collect();
    if let Err(e) = state.catalog.upsert_files(&repo_id, &rows).await {
        return internal(&e);
    }

    // Selection: explicit file list > patterns (glob) + quant (substring match).
    let explicit: std::collections::HashSet<&str> = req.files.iter().map(String::as_str).collect();
    let selected: Vec<_> = rows
        .iter()
        .filter(|f| {
            if !explicit.is_empty() {
                return explicit.contains(f.path.as_str());
            }
            let pat_ok = req.patterns.is_empty()
                || req
                    .patterns
                    .iter()
                    .any(|p| cf_core::util::glob_match(p, &f.path));
            let quant_ok = req.quant.is_empty()
                || req
                    .quant
                    .iter()
                    .any(|q| f.path.to_lowercase().contains(&q.to_lowercase()));
            pat_ok && quant_ok
        })
        .collect();

    if selected.is_empty() {
        return bad_request(t(Msg::ErrNoFilesMatch, lang));
    }

    // Enqueue.
    let mut added = 0;
    let mut skipped = 0;
    for f in &selected {
        match state.queue.enqueue(&repo_id, kind, &f.path, Some(f.size)).await {
            Ok((_, true)) => added += 1,
            Ok((_, false)) => skipped += 1,
            Err(e) => {
                tracing::warn!("could not enqueue {}: {e:#}", f.path);
                skipped += 1;
            }
        }
    }
    Json(json!({
        "repo": repo_id,
        "added": added,
        "skipped": skipped,
        "files": selected.iter().map(|f| json!({ "path": f.path, "size": f.size })).collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn dash_cancel_job(State(state): State<Arc<WebState>>, Path(id): Path<String>) -> Response {
    match state.queue.set_status(&id, JobStatus::Cancelled, Some("cancelled by user")).await {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => internal(&e),
    }
}

async fn dash_retry_job(State(state): State<Arc<WebState>>, Path(id): Path<String>) -> Response {
    match state.catalog.get_job(&id).await {
        Ok(Some(_)) => match state.queue.requeue(&id).await {
            // `requeued: false` → the job is already active or finished; the client still refreshes the list.
            Ok(moved) => Json(json!({ "ok": true, "requeued": moved })).into_response(),
            Err(e) => internal(&e),
        },
        Ok(None) => not_found(),
        Err(e) => internal(&e),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct PreviewReq {
    pub url: String,
}

/// Previews an HF link: repo info + file list (no download).
async fn dash_preview(State(state): State<Arc<WebState>>, lang: Lang, Json(req): Json<PreviewReq>) -> Response {
    let Some((kind, repo)) = parse_hf_url(&req.url) else {
        return bad_request(t(Msg::ErrHfLinkShort, lang));
    };
    let info = match state.upstream.repo_info(kind, &repo).await {
        Ok(v) => v,
        Err(e) => return bad_request(&crate::i18n::fmt1(Msg::ErrUpstreamPlain, lang, e)),
    };
    let sha = info.get("sha").and_then(|v| v.as_str()).unwrap_or("main").to_string();
    let files = state
        .upstream
        .tree(kind, &repo, &sha, true)
        .await
        .unwrap_or_default();
    let total: u64 = files.iter().map(|f| f.size).sum();
    // Mark files already in storage (they are not downloaded again).
    let id = format!("{}/{}", kind.as_str(), repo);
    let have: std::collections::HashSet<String> = state
        .catalog
        .list_files(&id)
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|f| f.stored)
        .map(|f| f.path)
        .collect();
    Json(json!({
        "kind": kind.as_str(),
        "repo": repo,
        "sha": sha,
        "total_size": total,
        "gated": info.get("gated").and_then(|v| v.as_bool()).unwrap_or(false),
        "license": info.get("cardData").and_then(|c| c.get("license")).and_then(|v| v.as_str()),
        "files": files
            .iter()
            .map(|f| json!({ "path": f.path, "size": f.size, "lfs": f.is_lfs, "stored": have.contains(&f.path) }))
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

/// Live event stream (Server-Sent Events): job status + progress.
/// A slow client that falls behind on the channel gets `resync` and refetches the list.
async fn dash_events(State(state): State<Arc<WebState>>) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use tokio::sync::broadcast::error::RecvError;

    let rx = state.events.subscribe();
    let stream = futures::stream::unfold(rx, |mut rx| async move {
        let data = match rx.recv().await {
            Ok(ev) => ev.to_json(),
            Err(RecvError::Lagged(_)) => r#"{"type":"resync"}"#.to_string(),
            Err(RecvError::Closed) => return None,
        };
        Some((Ok::<_, std::convert::Infallible>(Event::default().data(data)), rx))
    });
    // Send a first chunk right away (comment + reconnect hint). Reverse proxies such as
    // Traefik may hold the response until the first body bytes arrive; without this the
    // browser only sees the stream open at the first event or keep-alive.
    let hello = futures::stream::once(async {
        Ok::<_, std::convert::Infallible>(Event::default().comment("connected").retry(std::time::Duration::from_secs(3)))
    });
    let mut resp = Sse::new(futures::StreamExt::chain(hello, stream))
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15)))
        .into_response();
    let h = resp.headers_mut();
    h.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-cache, no-transform"));
    // Tells nginx-style proxies not to buffer (ignored by others).
    h.insert("x-accel-buffering", header::HeaderValue::from_static("no"));
    resp
}

/// Recent event log entries.
async fn dash_log(State(state): State<Arc<WebState>>) -> Response {
    let events = state.catalog.recent_events(100).await.unwrap_or_default();
    let list: Vec<Value> = events
        .into_iter()
        .map(|(at, repo, msg)| json!({ "at": at, "repo": repo, "message": msg }))
        .collect();
    Json(json!({ "events": list })).into_response()
}

#[derive(Debug, serde::Deserialize)]
pub struct SettingsPatch {
    pub storage: Option<Value>,
    pub upstream: Option<Value>,
    pub jobs: Option<Value>,
    pub auth: Option<Value>,
}

/// Returns the settings (admin only — `needs_admin`). Sensitive fields come back
/// MASKED: NAS host/user, proxy and HF token content never appear in plain text (STATUS #9).
async fn dash_get_settings(State(state): State<Arc<WebState>>) -> Response {
    let storage = match &state.config.storage {
        cf_core::config::StorageCfg::Local { path } => {
            json!({ "backend": "local", "path": path.display().to_string() })
        }
        cf_core::config::StorageCfg::Smb { host, share, mount, username, .. } => json!({
            "backend": "smb",
            "path": mount.display().to_string(),
            "nas_host": pages::mask_secret(host),
            "share": share,
            "nas_user": pages::mask_secret(username),
        }),
    };
    Json(json!({
        "server": { "host": state.config.server.host, "port": state.config.server.port },
        "storage": storage,
        "upstream": {
            "endpoint": state.config.upstream.endpoint,
            "proxy": state.config.upstream.proxy.as_deref().map(pages::mask_secret),
            "token_set": state.config.upstream.token.is_some(),
        },
        "jobs": {
            "concurrency": state.config.jobs.concurrency,
            "segments": state.config.jobs.segments,
        },
        "auth": {
            "mode": state.auth.mode().as_str(),
            // Bool equivalent for old clients (lan/all → true).
            "require_tokens": state.auth.require_tokens(),
            "users": state.catalog.count_users().await.unwrap_or(0),
            "active_tokens": state.catalog.active_token_count().await.unwrap_or(0),
        },
    }))
    .into_response()
}

async fn dash_put_settings(State(state): State<Arc<WebState>>, lang: Lang, Json(patch): Json<SettingsPatch>) -> Response {
    // Note: password/token fields can only be updated through this endpoint; the file is written with 0600.
    let mut cfg = (*state.config).clone();
    if let Some(v) = patch.storage {
        if let Ok(new) = serde_json::from_value::<cf_core::config::StorageCfg>(v) {
            cfg.storage = new;
        }
    }
    if let Some(v) = patch.upstream {
        if let Some(ep) = v.get("endpoint").and_then(|x| x.as_str()) {
            cfg.upstream.endpoint = ep.to_string();
        }
        // An empty (or masked) field = no change: the page shows sensitive values
        // masked, and saving keeps the existing value (STATUS #9).
        if let Some(proxy) = v.get("proxy").and_then(|x| x.as_str()).map(str::trim).filter(|s| !s.is_empty() && !s.contains('•')) {
            cfg.upstream.proxy = Some(proxy.to_string());
        }
        if let Some(token) = v.get("token").and_then(|x| x.as_str()).filter(|s| !s.is_empty() && !s.contains('•')) {
            cfg.upstream.token = Some(token.to_string());
        }
    }
    if let Some(v) = patch.jobs {
        if let Some(c) = v.get("concurrency").and_then(|x| x.as_u64()) {
            cfg.jobs.concurrency = c as usize;
        }
        if let Some(s) = v.get("segments").and_then(|x| x.as_u64()) {
            cfg.jobs.segments = s as usize;
        }
    }
    if let Some(v) = patch.auth {
        // New format: `mode` = "off" | "lan" | "all". Old format: bool `require_tokens`.
        if let Some(m) = v.get("mode").and_then(|x| x.as_str()) {
            match cf_core::config::TokenMode::parse(m) {
                Some(mode) => {
                    cfg.auth.require_tokens = mode;
                    state.auth.set_mode(mode);
                }
                None => return bad_request(t(Msg::ErrAuthMode, lang)),
            }
        } else if let Some(b) = v.get("require_tokens").and_then(|x| x.as_bool()) {
            let mode = if b { cf_core::config::TokenMode::All } else { cf_core::config::TokenMode::Off };
            cfg.auth.require_tokens = mode;
            state.auth.set_mode(mode);
        }
    }
    if let Err(e) = cfg.sanity() {
        return bad_request(&e.to_string());
    }
    // Persist: write to the config file.
    let path = config_write_path();
    if let Err(e) = cfg.save(&path) {
        return internal(&e);
    }
    Json(json!({ "ok": true, "path": path.display().to_string() })).into_response()
}


/// Storage test / change.
/// - `local`: probes writability of an existing folder.
/// - `smb`: mounts the share (gio) or checks an already-mounted path; with `apply`
///   it is written to the config (effective after a server restart).
#[derive(Debug, serde::Deserialize)]
pub struct StorageTestReq {
    pub backend: String,
    /// local: folder path; smb: mount point
    pub host: Option<String>,
    pub share: Option<String>,
    pub nas_host: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub domain: Option<String>,
    #[serde(default)]
    pub apply: bool,
}

async fn dash_storage_test(
    State(state): State<Arc<WebState>>,
    lang: Lang,
    Json(req): Json<StorageTestReq>,
) -> Response {
    match req.backend.as_str() {
        "local" => {
            let Some(path) = req.host.as_deref().map(str::trim).filter(|p| !p.is_empty()) else {
                return bad_request(t(Msg::ErrPathEmpty, lang));
            };
            let dir = std::path::PathBuf::from(path);
            match probe_dir(&dir, lang).await {
                Ok(()) => {
                    if req.apply {
                        let mut cfg = (*state.config).clone();
                        cfg.storage = cf_core::config::StorageCfg::Local { path: dir.clone() };
                        if let Err(e) = cfg.save(&config_write_path()) {
                            return internal(&e);
                        }
                    }
                    Json(json!({ "ok": true, "backend": "local", "path": path, "applied": req.apply }))
                        .into_response()
                }
                Err(msg) => bad_request(&msg),
            }
        }
        "smb" => {
            // The page shows NAS host/user masked: an empty or masked value must
            // keep the stored one (STATUS #9, "empty = don't change").
            let (cur_host, cur_user) = match &state.config.storage {
                cf_core::config::StorageCfg::Smb { host, username, .. } => {
                    (host.clone(), username.clone())
                }
                _ => (String::new(), String::new()),
            };
            let keep = |s: &str, cur: &str| -> String {
                let t = s.trim();
                if t.is_empty() || t.contains('•') {
                    cur.to_string()
                } else {
                    t.to_string()
                }
            };
            let nas_host = keep(req.nas_host.as_deref().unwrap_or(""), &cur_host);
            let username = keep(req.username.as_deref().unwrap_or(""), &cur_user);
            let share = req.share.as_deref().unwrap_or("").trim().to_string();
            let mount = req.host.as_deref().unwrap_or("/mnt/nas").trim().to_string();
            if nas_host.is_empty() || share.is_empty() {
                return bad_request(t(Msg::ErrNasRequired, lang));
            }
            // 1) Use the mount point directly if it IS REALLY a network mount.
            //    (A local folder does not count as a NAS — catches an accidental "./data".)
            let mount_path = std::path::PathBuf::from(&mount);
            let mut note = String::new();
            if let Some(kind) = cf_storage::smb::network_mount_kind(&mount_path) {
                if let Err(msg) = probe_dir(&mount_path, lang).await {
                    return bad_request(&msg);
                }
                note = crate::i18n::fmt1(Msg::NoteMountUsed, lang, kind);
            } else if tokio::fs::metadata(&mount_path).await.map(|m| m.is_dir()).unwrap_or(false) {
                return bad_request(&crate::i18n::fmt2(
                    Msg::ErrLocalDir,
                    lang,
                    mount_path.display(),
                    cf_storage::smb::fstab_hint(&nas_host, &share, &mount),
                ));
            }
            // 2) Otherwise try mounting with gio (user level).
            let mut resolved = mount_path.clone();
            // When mounted with gio the data lives under gvfs's own path: write that to the config too.
            let mut mount_for_save = mount_path.clone();
            if note.is_empty() {
                match cf_storage::smb::ensure_mounted(
                    &nas_host,
                    &share,
                    &username,
                    req.password.as_deref().unwrap_or(""),
                    req.domain.as_deref(),
                )
                .await
                {
                    Ok(p) => {
                        resolved = p.clone();
                        mount_for_save = p.clone();
                        note = crate::i18n::fmt1(Msg::NoteGioMounted, lang, p.display());
                    }
                    Err(e) => {
                        return bad_request(&crate::i18n::fmt2(
                            Msg::ErrGioFail,
                            lang,
                            e,
                            cf_storage::smb::fstab_hint(&nas_host, &share, &mount),
                        ));
                    }
                }
            }
            if let Err(msg) = probe_dir(&resolved, lang).await {
                return bad_request(&msg);
            }
            let hint = cf_storage::smb::fstab_hint(&nas_host, &share, &mount);
            if req.apply {
                let mut cfg = (*state.config).clone();
                let mut password = zeroize::Zeroizing::new(req.password.clone().unwrap_or_default());
                if password.is_empty() {
                    // Keep the existing password.
                    if let cf_core::config::StorageCfg::Smb { password: old, .. } = &cfg.storage {
                        password = old.clone();
                    }
                }
                cfg.storage = cf_core::config::StorageCfg::Smb {
                    host: nas_host.clone(),
                    share: share.clone(),
                    mount: mount_for_save.clone(),
                    subdir: Default::default(),
                    username: username.clone(),
                    password,
                    domain: req.domain.clone(),
                };
                if let Err(e) = cfg.sanity() {
                    return bad_request(&e.to_string());
                }
                if let Err(e) = cfg.save(&config_write_path()) {
                    return internal(&e);
                }
            }
            Json(json!({
                "ok": true, "backend": "smb", "path": resolved.display().to_string(),
                "note": note, "fstab": hint, "applied": req.apply,
            }))
            .into_response()
        }
        _ => bad_request(t(Msg::ErrUnknownBackend, lang)),
    }
}

/// Does the folder exist and is it writable (without creating it).
async fn probe_dir(dir: &std::path::Path, lang: Lang) -> std::result::Result<(), String> {
    match tokio::fs::metadata(dir).await {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err(t(Msg::ErrNotDir, lang).into()),
        Err(_) => return Err(t(Msg::ErrNoDir, lang).into()),
    }
    let probe = dir.join(format!(".cosmicface-write-test-{}", std::process::id()));
    match tokio::fs::write(&probe, b"ok").await {
        Ok(()) => {
            let _ = tokio::fs::remove_file(&probe).await;
            Ok(())
        }
        Err(e) => Err(crate::i18n::fmt1(Msg::ErrUnwritable, lang, e)),
    }
}

// ------------------------------------------------------------------ helpers

fn bad_request(msg: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        [(header::CONTENT_TYPE, "application/json")],
        json!({ "error": msg }).to_string(),
    )
        .into_response()
}

fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "application/json")],
        json!({ "error": "Not Found" }).to_string(),
    )
        .into_response()
}

fn internal(e: &anyhow::Error) -> Response {
    tracing::warn!(?e, "internal error");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        [(header::CONTENT_TYPE, "application/json")],
        json!({ "error": "Internal Server Error" }).to_string(),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hf_urls() {
        let m = |u: &str| parse_hf_url(u).map(|(k, r)| (k.as_str().to_string(), r));
        assert_eq!(m("https://huggingface.co/unsloth/Llama-3.2-1B-Instruct-GGUF"), Some(("model".into(), "unsloth/Llama-3.2-1B-Instruct-GGUF".into())));
        assert_eq!(m("https://huggingface.co/unsloth/X-GGUF/tree/main?show=1"), Some(("model".into(), "unsloth/X-GGUF".into())));
        assert_eq!(m("https://hf.co/datasets/HuggingFaceFW/fineweb/"), Some(("dataset".into(), "HuggingFaceFW/fineweb".into())));
        assert_eq!(m("huggingface.co/Qwen/Qwen3-8B"), Some(("model".into(), "Qwen/Qwen3-8B".into())));
        assert_eq!(m("Qwen/Qwen3-0.6B"), Some(("model".into(), "Qwen/Qwen3-0.6B".into())));
        assert_eq!(m("https://evil.example/a/b"), None);
        assert_eq!(m("https://huggingface.co/onlyorg"), None);
    }
}

// ------------------------------------------------------------------ deletion

#[derive(Debug, serde::Deserialize)]
pub struct ConfirmReq {
    #[serde(default)]
    pub confirm: String,
    /// Repo name (the text that must be typed to confirm deletion).
    #[serde(default)]
    pub expect: String,
}

/// Deletes the repo entirely. Confirmation: `confirm` = repo name (e.g. "unsloth/Qwen3-8B").
async fn dash_delete_repo(
    State(state): State<Arc<WebState>>,
    Path(id): Path<String>,
    lang: Lang,
    Json(req): Json<ConfirmReq>,
) -> Response {
    let Ok(Some(r)) = state.catalog.get_repo(&id).await else {
        return not_found();
    };
    if req.confirm.trim() != r.repo_id {
        return bad_request(&crate::i18n::fmt1(Msg::ErrConfirmRepo, lang, r.repo_id));
    }
    match state.maint.delete_repo(&id).await {
        Ok(rep) => Json(json!({ "ok": true, "report": rep })).into_response(),
        Err(e) => bad_request(&format!("{e:#}")),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct FilesReq {
    pub paths: Vec<String>,
}

/// Deletes one or more files from the repo (from all versions).
async fn dash_delete_files(
    State(state): State<Arc<WebState>>,
    Path(id): Path<String>,
    lang: Lang,
    Json(req): Json<FilesReq>,
) -> Response {
    if req.paths.is_empty() {
        return bad_request(t(Msg::ErrNoFilesSpecified, lang));
    }
    let mut total = cf_maint::FreeReport::default();
    let mut errors = Vec::new();
    for p in &req.paths {
        match state.maint.delete_file(&id, p).await {
            Ok(r) => {
                total.files += r.files;
                total.bytes_freed += r.bytes_freed;
                total.blobs_deleted += r.blobs_deleted;
                total.jobs_cancelled += r.jobs_cancelled;
            }
            Err(e) => errors.push(format!("{p}: {e:#}")),
        }
    }
    Json(json!({ "ok": errors.is_empty(), "report": total, "errors": errors })).into_response()
}

/// The repo's versions (snapshots) + the active one.
async fn dash_versions(State(state): State<Arc<WebState>>, Path(id): Path<String>) -> Response {
    let Ok(Some(r)) = state.catalog.get_repo(&id).await else {
        return not_found();
    };
    let snaps = state
        .store
        .list_snapshots(r.kind.as_str(), &r.repo_id)
        .await
        .unwrap_or_default();
    let active = r.revision.clone();
    Json(json!({
        "repo": id,
        "active": active,
        "versions": snaps
            .into_iter()
            .map(|s| json!({
                "revision": s.revision,
                "files": s.files,
                "stored": s.stored,
                "size": s.size,
                "modified": s.modified,
                "active": Some(&s.revision) == active.as_ref(),
            }))
            .collect::<Vec<_>>(),
    }))
    .into_response()
}

async fn dash_delete_version(
    State(state): State<Arc<WebState>>,
    Path((id, rev)): Path<(String, String)>,
    lang: Lang,
) -> Response {
    // rev is used as a folder name (`snapshots/{rev}` + remove_dir_all).
    if !cf_core::util::valid_rev(&rev) {
        return bad_request(t(Msg::ErrBadRev, lang));
    }
    match state.maint.delete_version(&id, &rev).await {
        Ok(rep) => Json(json!({ "ok": true, "report": rep })).into_response(),
        Err(e) => bad_request(&format!("{e:#}")),
    }
}

// ------------------------------------------------------------------ editing

#[derive(Debug, serde::Deserialize)]
pub struct EditReq {
    pub notes: Option<String>,
    pub tags: Option<Vec<String>>,
    pub pinned: Option<bool>,
    pub hidden: Option<bool>,
    pub ollama_name: Option<String>,
}

async fn dash_edit_repo(
    State(state): State<Arc<WebState>>,
    Path(id): Path<String>,
    lang: Lang,
    Json(req): Json<EditReq>,
) -> Response {
    let Ok(Some(_)) = state.catalog.get_repo(&id).await else {
        return not_found();
    };
    let mut x = match state.catalog.get_extra(&id).await {
        Ok(x) => x,
        Err(e) => return internal(&e.into()),
    };
    if let Some(n) = req.notes {
        x.notes = Some(n).filter(|s| !s.trim().is_empty());
    }
    if let Some(t) = req.tags {
        x.tags = t
            .into_iter()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty() && s.len() <= 32)
            .take(16)
            .collect();
        x.tags.sort();
        x.tags.dedup();
    }
    if let Some(v) = req.pinned {
        x.pinned = v;
    }
    if let Some(v) = req.hidden {
        x.hidden = v;
    }
    if let Some(n) = req.ollama_name {
        let n = n.trim().to_lowercase();
        // Ollama name: lowercase, digits, `-`, `_`, `.`
        if !n.is_empty()
            && !(n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
                && n.len() <= 64)
        {
            return bad_request(t(Msg::ErrOllamaName, lang));
        }
        x.ollama_name = Some(n).filter(|s| !s.is_empty());
    }
    if let Err(e) = state.catalog.set_extra(&id, &x).await {
        return internal(&e.into());
    }
    Json(json!({ "ok": true, "extra": x })).into_response()
}

/// All tags (for the filter chips, with usage counts).
async fn dash_tags(State(state): State<Arc<WebState>>) -> Response {
    let mut count: std::collections::BTreeMap<String, usize> = Default::default();
    for (_, x) in state.catalog.all_extras().await.unwrap_or_default() {
        for t in x.tags {
            *count.entry(t).or_default() += 1;
        }
    }
    Json(json!({
        "tags": count.into_iter().map(|(t, n)| json!({ "tag": t, "count": n })).collect::<Vec<_>>()
    }))
    .into_response()
}

// ------------------------------------------------------------------ updates

/// Update status of stored repos (from the catalog; no network access).
async fn dash_updates(State(state): State<Arc<WebState>>) -> Response {
    let mut out = Vec::new();
    for (id, x) in state.catalog.all_extras().await.unwrap_or_default() {
        let Ok(Some(r)) = state.catalog.get_repo(&id).await else { continue };
        let available = matches!((&r.revision, &x.latest_sha), (Some(a), Some(b)) if a != b)
            || (r.revision.is_none() && x.latest_sha.is_some());
        if available {
            out.push(json!({
                "repo": id,
                "repo_id": r.repo_id,
                "kind": r.kind,
                "current": r.revision,
                "latest": x.latest_sha,
                "checked_at": x.latest_checked,
                "pinned": x.pinned,
            }));
        }
    }
    Json(json!({ "count": out.len(), "updates": out })).into_response()
}

async fn dash_update_check(State(state): State<Arc<WebState>>, Path(id): Path<String>) -> Response {
    if state.catalog.get_repo(&id).await.ok().flatten().is_none() {
        return not_found();
    }
    Json(state.updates.check(&id).await).into_response()
}

/// Checks all: it may time out, so the client can also call them one by one.
async fn dash_update_check_all(State(state): State<Arc<WebState>>) -> Response {
    Json(json!({ "results": state.updates.check_all().await })).into_response()
}

#[derive(Debug, serde::Deserialize)]
pub struct ApplyReq {
    /// New commit from the check (falls back to the current latest_sha when empty).
    pub revision: Option<String>,
}

/// Applies the update:
/// 1. Fetches the new commit's file list and writes it to the catalog (size/etag from the new version).
/// 2. Moves the active version to the new commit (the old manifest STAYS on disk:
///    clients like Strata may still request the old version via `resolve/<old sha>/...`).
/// 3. Only missing/changed files are enqueued.
async fn dash_update_apply(
    State(state): State<Arc<WebState>>,
    Path(id): Path<String>,
    lang: Lang,
    Json(req): Json<ApplyReq>,
) -> Response {
    let extra = state.catalog.get_extra(&id).await.unwrap_or_default();
    if extra.pinned {
        return bad_request(t(Msg::ErrPinned, lang));
    }
    let chk = state.updates.check(&id).await;
    if let Some(err) = chk.error.as_deref() {
        return bad_request(&crate::i18n::fmt1(Msg::ErrCheckFailed, lang, err));
    }
    let Some(rev) = req.revision.or(chk.latest.clone()) else {
        return bad_request(t(Msg::ErrNoNewVersion, lang));
    };
    // rev is written to the catalog's revision field and becomes the manifest path/dir name.
    if !cf_core::util::valid_rev(&rev) {
        return bad_request(t(Msg::ErrBadRevName, lang));
    }
    if chk.current.as_deref() == Some(rev.as_str()) {
        return Json(json!({ "ok": true, "added": 0, "message": t(Msg::ErrUpToDate, lang) })).into_response();
    }
    let Ok(Some(repo)) = state.catalog.get_repo(&id).await else {
        return not_found();
    };
    let tree = match state.updates.client.tree(repo.kind, &repo.repo_id, &rev, true).await {
        Ok(t) => t,
        Err(e) => return bad_request(&crate::i18n::fmt1(Msg::ErrTreeFetch, lang, format!("{e:#}"))),
    };
    let known = state.catalog.list_files(&id).await.unwrap_or_default();
    let by_path: std::collections::HashMap<&str, &cf_core::model::File> =
        known.iter().map(|f| (f.path.as_str(), f)).collect();
    let changed: Vec<String> = tree
        .iter()
        .filter(|t| match by_path.get(t.path.as_str()) {
            Some(f) => f.blob_sha != t.blob_sha || !f.stored,
            None => true,
        })
        .map(|t| t.path.clone())
        .collect();
    // 1) File records of the new version.
    let rows: Vec<cf_core::model::FileRow> = tree
        .iter()
        .map(|t| cf_core::model::FileRow {
            path: t.path.clone(),
            size: t.size,
            blob_sha: t.blob_sha.clone(),
            etag: t.etag.clone(),
            is_lfs: t.is_lfs,
        })
        .collect();
    if let Err(e) = state.catalog.upsert_files(&id, &rows).await {
        return internal(&e.into());
    }
    // Removed files: drop from the catalog (the disk block is cleaned later if unreferenced).
    let tree_paths: std::collections::HashSet<&str> = tree.iter().map(|t| t.path.as_str()).collect();
    for f in &known {
        if !tree_paths.contains(f.path.as_str()) {
            let _ = state.catalog.delete_file(&id, &f.path).await;
        }
    }
    // 2) Active version.
    if let Err(e) = state.maint.promote(&id, &rev).await {
        return internal(&e);
    }
    // 3) Enqueue the changed files.
    match state.maint.apply_update(&id, &rev, &changed).await {
        Ok(added) => Json(json!({ "ok": true, "revision": rev, "added": added, "files": changed.len() }))
            .into_response(),
        Err(e) => bad_request(&format!("{e:#}")),
    }
}

/// Cleans up orphaned blobs (deletion leftovers, cancelled downloads).
async fn dash_prune(State(state): State<Arc<WebState>>) -> Response {
    match state.maint.prune().await {
        Ok(rep) => Json(json!({ "ok": true, "report": rep })).into_response(),
        Err(e) => internal(&e),
    }
}
