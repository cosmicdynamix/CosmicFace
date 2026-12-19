//! Authentication: user password (Argon2), session cookie (HMAC) and API tokens.
//!
//! Design:
//! - Users live in SQLite; passwords are stored as Argon2 PHC digests.
//! - Session cookie is `uid.exp.sig`; the signing key is derived from the server secret
//!   plus the user's password digest. When the password changes, that user's old
//!   sessions are invalidated automatically.
//! - API tokens are never stored in plain text: only `sha256(token)` is kept, and the
//!   full token is shown exactly once at creation time.
//! - Token enforcement on client endpoints (`/api`, `/v2`, `resolve`) is a mode
//!   (`auth.require_tokens`: `off|lan|all`); in `lan` mode only requests coming from
//!   the internet must present a token (LAN classification: [`net`]).
//! - Argon2 hashing runs on `spawn_blocking`: tokio workers are never blocked.

use std::sync::Arc;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use cf_core::config::TokenMode;
use cf_core::model::{Role, User};
use cf_core::Catalog;
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

pub mod net;

pub const COOKIE: &str = "cf_session";
const MAX_AGE_SECS: u64 = 7 * 24 * 3600;
const SECRET_KEY: &str = "auth_secret";

/// Fake digest verified against unknown usernames (timing equalisation).
/// Generated once on first use; costs the same as a real digest.
fn dummy_password_hash() -> &'static str {
    use std::sync::OnceLock;
    static H: OnceLock<String> = OnceLock::new();
    H.get_or_init(|| {
        // Fixed input: hashing always succeeds.
        let salt = SaltString::encode_b64(b"cosmicface-dummy").expect("fixed salt failed to encode");
        Argon2::default()
            .hash_password(b"cosmicface-dummy-password", &salt)
            .map(|h| h.to_string())
            .expect("dummy digest could not be produced")
    })
}

/// The session owner (attached to the request context).
#[derive(Debug, Clone)]
pub struct Principal {
    pub user_id: i64,
    pub username: String,
    pub role: Role,
}

impl Principal {
    pub fn is_admin(&self) -> bool {
        self.role.is_admin()
    }
    /// JSON conversion (for the panel toolbar).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.user_id,
            "username": self.username,
            "role": self.role.as_str(),
            "admin": self.is_admin(),
        })
    }
}

impl From<&User> for Principal {
    fn from(u: &User) -> Self {
        Principal { user_id: u.id, username: u.username.clone(), role: u.role }
    }
}

pub struct Auth {
    catalog: Arc<Catalog>,
    secret: [u8; 32],
    /// Token enforcement mode on client endpoints (changeable from the panel).
    mode: std::sync::atomic::AtomicU8,
    /// Plain-text tokens from the old configuration (backwards compatibility).
    legacy_tokens: Vec<String>,
}

impl Auth {
    /// Opens the store; reads the server secret from the catalog or generates it on first run.
    pub async fn open(
        catalog: Arc<Catalog>,
        require_tokens: TokenMode,
        legacy_tokens: Vec<String>,
    ) -> anyhow::Result<Arc<Self>> {
        let secret = match catalog.get_kv(SECRET_KEY).await? {
            Some(v) => {
                let raw = hex::decode(v.trim()).unwrap_or_default();
                let mut out = [0u8; 32];
                if raw.len() == 32 {
                    out.copy_from_slice(&raw);
                } else {
                    out = random_bytes(32)?.try_into().unwrap();
                    catalog.set_kv(SECRET_KEY, &hex::encode(out)).await?;
                }
                out
            }
            None => {
                let s: [u8; 32] = random_bytes(32)?.try_into().unwrap();
                catalog.set_kv(SECRET_KEY, &hex::encode(s)).await?;
                s
            }
        };
        Ok(Arc::new(Self {
            catalog,
            secret,
            mode: std::sync::atomic::AtomicU8::new(require_tokens as u8),
            legacy_tokens,
        }))
    }

    /// Is there at least one user? If not, the panel is in setup mode.
    pub async fn enabled(&self) -> bool {
        self.catalog.count_users().await.map(|n| n > 0).unwrap_or(false)
    }

    /// Access mode (`off|lan|all`).
    pub fn mode(&self) -> TokenMode {
        match self.mode.load(std::sync::atomic::Ordering::Relaxed) {
            1 => TokenMode::Lan,
            2 => TokenMode::All,
            _ => TokenMode::Off,
        }
    }

    pub fn set_mode(&self, m: TokenMode) {
        self.mode.store(m as u8, std::sync::atomic::Ordering::Relaxed);
    }

    /// Legacy bool API: is token enforcement on (`lan`/`all` → true)?
    pub fn require_tokens(&self) -> bool {
        !matches!(self.mode(), TokenMode::Off)
    }

    // ------------------------------------------------------------ password

    pub fn hash_password(pw: &str) -> anyhow::Result<String> {
        anyhow::ensure!(pw.chars().count() >= 8, "password must be at least 8 characters");
        let raw = random_bytes(16)?;
        let salt = SaltString::encode_b64(&raw)
            .map_err(|e| anyhow::anyhow!("salt encoding failed: {e}"))?;
        Argon2::default()
            .hash_password(pw.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| anyhow::anyhow!("password hashing failed: {e}"))
    }

    pub fn verify_password(hash: &str, pw: &str) -> bool {
        let Ok(parsed) = PasswordHash::new(hash) else { return false };
        Argon2::default().verify_password(pw.as_bytes(), &parsed).is_ok()
    }

    /// Argon2 is a blocking task, so it runs on `spawn_blocking`: if SMB/CIFS stalls,
    /// tokio workers must not freeze (STATUS P5).
    pub async fn hash_password_async(pw: &str) -> anyhow::Result<String> {
        let pw = pw.to_string();
        tokio::task::spawn_blocking(move || Self::hash_password(&pw))
            .await
            .map_err(|e| anyhow::anyhow!("password hashing task failed to run: {e}"))?
    }

    /// Like [`verify_password`], but verification also runs on `spawn_blocking`.
    pub async fn verify_password_async(hash: &str, pw: &str) -> bool {
        let (hash, pw) = (hash.to_string(), pw.to_string());
        tokio::task::spawn_blocking(move || Self::verify_password(&hash, &pw))
            .await
            .unwrap_or(false)
    }

    // ------------------------------------------------------------ login

    /// Verifies username + password. Disabled accounts cannot log in.
    ///
    /// Even when the user does not exist, an equally expensive Argon2 verification
    /// runs against a fake digest: returning early would leak username existence
    /// through response time.
    pub async fn login(&self, username: &str, password: &str) -> Option<User> {
        let user = self.catalog.get_user_by_name(username.trim()).await.ok().flatten();
        let Some(user) = user else {
            Self::verify_password_async(dummy_password_hash(), password).await;
            return None;
        };
        if user.disabled {
            // Even for a disabled account, the real verification cost is paid.
            Self::verify_password_async(&user.password_hash, password).await;
            return None;
        }
        Self::verify_password_async(&user.password_hash, password).await.then_some(user)
    }

    /// Verifies a person's own password (before changing it).
    pub async fn check_password(&self, user_id: i64, pw: &str) -> bool {
        match self.catalog.get_user(user_id).await {
            Ok(Some(u)) => Self::verify_password_async(&u.password_hash, pw).await,
            _ => false,
        }
    }

    // ------------------------------------------------------------ session

    fn session_key(secret: &[u8; 32], password_hash: &str) -> [u8; 32] {
        let mut d = Sha256::new();
        d.update(b"cosmicface-session-v2\0");
        d.update(secret);
        d.update(password_hash.as_bytes());
        d.finalize().into()
    }

    /// Produces the session cookie value.
    pub fn issue_cookie(&self, user: &User) -> String {
        let exp = now() + MAX_AGE_SECS as i64;
        let key = Self::session_key(&self.secret, &user.password_hash);
        let sig = sign(&key, &format!("cf|{}|{}", user.id, exp));
        format!("{}.{}.{}", user.id, exp, sig)
    }

    /// Resolves the session owner from the cookie. `None` if the user was
    /// deleted or disabled.
    pub async fn principal(&self, headers: &http::HeaderMap) -> Option<Principal> {
        let value = cookie_value(headers, COOKIE)?;
        let mut parts = value.split('.');
        let uid: i64 = parts.next()?.parse().ok()?;
        let exp: i64 = parts.next()?.parse().ok()?;
        let sig = parts.next()?;
        if exp < now() {
            return None;
        }
        let user = self.catalog.get_user(uid).await.ok().flatten()?;
        if user.disabled {
            return None;
        }
        let key = Self::session_key(&self.secret, &user.password_hash);
        let raw = hex::decode(sig).ok()?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&key).ok()?;
        mac.update(format!("cf|{}|{}", uid, exp).as_bytes());
        mac.verify_slice(&raw).ok()?;
        Some(Principal::from(&user))
    }

    // ------------------------------------------------------------ API token

    /// Generates a new token: (plain token, hash, visible prefix).
    pub fn generate_token() -> anyhow::Result<(String, String, String)> {
        let raw = random_bytes(20)?;
        let plain = format!("cf_{}", hex::encode(raw));
        let prefix = plain[..11].to_string();
        let hash = hash_token(&plain);
        Ok((plain, hash, prefix))
    }

    /// Resolves an `Authorization: Bearer …` header (DB token or legacy plain token list).
    pub async fn bearer(&self, headers: &http::HeaderMap) -> Option<Principal> {
        let auth = headers.get(http::header::AUTHORIZATION)?.to_str().ok()?;
        let token = auth.strip_prefix("Bearer ").or_else(|| auth.strip_prefix("bearer "))?.trim();
        if token.is_empty() {
            return None;
        }
        match self.catalog.lookup_token(&hash_token(token)).await {
            Ok(Some((user, _))) => return Some(Principal::from(&user)),
            Ok(None) => {}
            Err(e) => tracing::warn!("token verification failed: {e:#}"),
        }
        // Backwards compatibility: plain tokens from the configuration (a simple
        // setup used only on the LAN).
        if self.legacy_tokens.iter().any(|t| !t.is_empty() && constant_eq(t, token)) {
            return Some(Principal { user_id: 0, username: "legacy-token".into(), role: Role::User });
        }
        None
    }

    /// Authorization for client endpoints: in `off` mode everyone passes; in `lan`
    /// mode only LAN clients pass; `all` (and internet clients in `lan` mode) must
    /// present a token.
    ///
    /// If `client_ip` is missing (ConnectInfo not attached) the client is not
    /// considered LAN — fail-closed behaviour.
    pub async fn check_client(&self, headers: &http::HeaderMap) -> bool {
        self.check_client_ip(headers, None).await
    }

    /// [`check_client`] — with the real client IP resolved via [`net::client_ip`].
    pub async fn check_client_ip(&self, headers: &http::HeaderMap, client_ip: Option<std::net::IpAddr>) -> bool {
        match self.mode() {
            TokenMode::Off => return true,
            TokenMode::Lan => {
                if client_ip.is_some_and(net::is_lan) {
                    return true;
                }
            }
            TokenMode::All => {}
        }
        self.bearer(headers).await.is_some()
    }

    /// Short identity for the audit log (username or token owner).
    pub async fn client_name(&self, headers: &http::HeaderMap) -> Option<String> {
        self.bearer(headers).await.map(|p| p.username)
    }
}

/// Generates a random dashboard password: 20 characters from an unambiguous
/// alphabet of exactly 32 symbols (lowercase letters and digits without `0`, `1`,
/// `l`, `o`), shown as 4 groups of 5 joined by `-` (the hyphens are part of the
/// password). `byte & 31` maps each random byte onto the alphabet without modulo
/// bias (32 divides 256).
pub fn generate_password() -> anyhow::Result<String> {
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let raw = random_bytes(20)?;
    let chars: Vec<char> = raw
        .iter()
        .map(|b| ALPHABET[(b & 31) as usize] as char)
        .collect();
    let groups: Vec<String> = chars.chunks(5).map(|g| g.iter().collect()).collect();
    Ok(groups.join("-"))
}

/// Resets the password of an existing user (recovery flow: `cosmicface reset-password`).
///
/// The username is trimmed and lowercased, a random password is generated and stored
/// as an Argon2 digest. Role and disabled state are never changed and no user is
/// created: an unknown user is an error, a disabled account is refused untouched.
/// Returns the new plain-text password exactly once.
pub async fn reset_password(catalog: &Catalog, username: &str) -> anyhow::Result<String> {
    let name = username.trim().to_lowercase();
    let user = match catalog.get_user_by_name(&name).await? {
        Some(u) => u,
        None => {
            let names: Vec<String> = catalog.list_users().await?.into_iter().map(|u| u.username).collect();
            anyhow::bail!(
                "user \"{name}\" not found{}",
                if names.is_empty() {
                    " and there are no users".to_string()
                } else {
                    format!("; existing users: {}", names.join(", "))
                }
            );
        }
    };
    anyhow::ensure!(!user.disabled, "account \"{name}\" is disabled; enable it first — nothing was changed");

    let password = generate_password()?;
    let hash = Auth::hash_password_async(&password).await?;
    catalog.update_user(user.id, Some(&hash), None, None).await?;
    Ok(password)
}

/// `sha256(token)` — hex.
pub fn hash_token(token: &str) -> String {
    let mut d = Sha256::new();
    d.update(token.as_bytes());
    hex::encode(d.finalize())
}

fn sign(key: &[u8; 32], msg: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("HMAC key");
    mac.update(msg.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// Constant-time comparison (prevents token leaks through a side channel).
fn constant_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn random_bytes(n: usize) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = vec![0u8; n];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| anyhow::anyhow!("random byte generation failed: {e}"))?;
    Ok(buf)
}

pub fn cookie_value<'a>(headers: &'a http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(http::header::COOKIE)?
        .to_str()
        .ok()?
        .split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub fn set_cookie(value: &str) -> String {
    set_cookie_secure(value, false)
}

/// Session cookie; `secure`: adds `; Secure` in HTTPS contexts (see [`net::cookie_secure`]).
pub fn set_cookie_secure(value: &str, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{COOKIE}={value}; Path=/; HttpOnly;{secure} SameSite=Lax; Max-Age={MAX_AGE_SECS}")
}

pub fn clear_cookie() -> String {
    format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let h = Auth::hash_password("long-password-123").unwrap();
        assert!(Auth::verify_password(&h, "long-password-123"));
        assert!(!Auth::verify_password(&h, "wrong-password"));
    }

    #[test]
    fn short_password_rejected() {
        assert!(Auth::hash_password("short").is_err());
    }

    #[test]
    fn token_format() {
        let (plain, hash, prefix) = Auth::generate_token().unwrap();
        assert!(plain.starts_with("cf_"));
        assert_eq!(plain.len(), 43);
        assert_eq!(hash, hash_token(&plain));
        assert!(plain.starts_with(&prefix));
    }

    #[test]
    fn generated_password_format() {
        for _ in 0..20 {
            let pw = generate_password().unwrap();
            // 4 groups of 5, joined by hyphens (the hyphens are part of the password).
            let groups: Vec<&str> = pw.split('-').collect();
            assert_eq!(groups.len(), 4, "not 4 groups: {pw}");
            assert!(groups.iter().all(|g| g.len() == 5), "group not 5 chars: {pw}");
            // Unambiguous alphabet only: no 0, 1, l, o, no uppercase, no other symbols.
            for c in pw.chars().filter(|c| *c != '-') {
                assert!(
                    c.is_ascii_lowercase() && !matches!(c, 'l' | 'o') || c.is_ascii_digit() && !matches!(c, '0' | '1'),
                    "bad character {c:?} in {pw}"
                );
            }
        }
        // Two calls must differ.
        assert_ne!(generate_password().unwrap(), generate_password().unwrap());
    }

    /// Fresh catalog per test (temp dir, like the cf-core tests); returns the
    /// catalog and its directory so the test can clean up.
    async fn temp_catalog(tag: &str) -> (Arc<Catalog>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("cf-auth-test-{}-{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        let cat = Catalog::open(&dir.join("test.db")).await.unwrap();
        (cat, dir)
    }

    #[tokio::test]
    async fn reset_password_replaces_old_and_keeps_role() {
        let (catalog, dir) = temp_catalog("reset").await;
        let old_hash = Auth::hash_password("old-password-123").unwrap();
        catalog.create_user("admin", &old_hash, Role::Admin).await.unwrap();

        let new_pw = reset_password(&catalog, "admin").await.unwrap();
        assert!(Auth::verify_password(&catalog.get_user(1).await.unwrap().unwrap().password_hash, &new_pw));
        assert!(!Auth::verify_password(&catalog.get_user(1).await.unwrap().unwrap().password_hash, "old-password-123"));
        // Role and disabled state untouched.
        let user = catalog.get_user(1).await.unwrap().unwrap();
        assert!(matches!(user.role, Role::Admin));
        assert!(!user.disabled);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn reset_password_unknown_user_errors() {
        let (catalog, _dir) = temp_catalog("unknown").await;
        catalog.create_user("alice", &Auth::hash_password("password-123").unwrap(), Role::User).await.unwrap();

        let err = reset_password(&catalog, "nobody").await.unwrap_err().to_string();
        assert!(err.contains("nobody"), "error must name the username: {err}");
        assert!(err.contains("alice"), "error must list existing users: {err}");
    }

    #[tokio::test]
    async fn reset_password_disabled_user_untouched() {
        let (catalog, _dir) = temp_catalog("disabled").await;
        let old_hash = Auth::hash_password("old-password-123").unwrap();
        let id = catalog.create_user("bob", &old_hash, Role::User).await.unwrap();
        catalog.update_user(id, None, None, Some(true)).await.unwrap();

        let err = reset_password(&catalog, "bob").await.unwrap_err().to_string();
        assert!(err.contains("disabled"), "error must say the account is disabled: {err}");
        // Hash and disabled state unchanged.
        let user = catalog.get_user(id).await.unwrap().unwrap();
        assert_eq!(user.password_hash, old_hash);
        assert!(user.disabled);
    }

    #[test]
    fn cookie_secure_flag() {
        let c = set_cookie_secure("abc", true);
        assert!(c.contains("; Secure"));
        assert!(c.contains("HttpOnly"));
        assert!(c.contains("SameSite=Lax"));
        assert!(!set_cookie("abc").contains("; Secure"));
    }
}