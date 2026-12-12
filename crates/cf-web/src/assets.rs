//! Static assets: CSS + JS (dashboard).

use axum::http::{header, HeaderValue};
use axum::response::{IntoResponse, Response};

pub const CSS: &str = include_str!("../assets/app.css");
pub const JS: &str = include_str!("../assets/app.js");

/// Inter (variable weight, latin) — embedded; no external (CDN) requests. License: assets/fonts/OFL.txt
pub const FONT_LATIN: &[u8] = include_bytes!("../assets/fonts/inter-latin-wght-normal.woff2");
/// Inter (variable weight, latin extended) — covers the Turkish extended-Latin glyphs.
pub const FONT_LATIN_EXT: &[u8] =
    include_bytes!("../assets/fonts/inter-latin-ext-wght-normal.woff2");

/// Content digest: appended to asset URLs as `?v=` to invalidate the browser cache.
pub fn version() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    CSS.hash(&mut h);
    JS.hash(&mut h);
    LOGIN_JS.hash(&mut h);
    FONT_LATIN.hash(&mut h);
    FONT_LATIN_EXT.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// Asset URLs are versioned with the content digest (`?v=`); the body never changes.
/// A one-year `immutable` cache is safe and spares the client from re-downloading on every page.
fn headers(ct: &'static str) -> [(axum::http::header::HeaderName, HeaderValue); 2] {
    [
        (header::CONTENT_TYPE, HeaderValue::from_static(ct)),
        (header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable")),
    ]
}

pub async fn css() -> Response {
    (headers("text/css; charset=utf-8"), CSS).into_response()
}

pub async fn js() -> Response {
    (headers("application/javascript; charset=utf-8"), JS).into_response()
}

pub const LOGIN_JS: &str = include_str!("../assets/login.js");

pub async fn login_js() -> Response {
    (headers("application/javascript; charset=utf-8"), LOGIN_JS).into_response()
}

/// woff2 is already compressed: applying gzip/br server-side is pointless (the
/// compression layer in app.rs filters out the `font/` content type).
pub async fn font_latin() -> Response {
    (headers("font/woff2"), FONT_LATIN).into_response()
}

pub async fn font_latin_ext() -> Response {
    (headers("font/woff2"), FONT_LATIN_EXT).into_response()
}
