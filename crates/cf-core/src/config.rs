//! CosmicFace configuration.
//!
//! Priority: command line > TOML file (`--config` or the default paths) > compile-time
//! defaults. Sensitive fields (HF token, SMB password, API token) are kept only in a
//! 0600-permission file; they are masked in `Debug` output.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Name of the application's configuration file.
pub const CONFIG_FILE: &str = "cosmicface.toml";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: ServerCfg,
    pub storage: StorageCfg,
    pub db: DbCfg,
    pub upstream: UpstreamCfg,
    pub jobs: JobsCfg,
    pub auth: AuthCfg,
    pub updates: UpdatesCfg,
}

/// Update check settings.
///
/// The check is **read-only**: it only compares the upstream's latest commit, nothing
/// is downloaded automatically. If a new version is available, the dashboard shows a badge/notification.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpdatesCfg {
    /// How often to check silently, in hours. `0` = background check disabled
    /// (only the "Check for updates" button works).
    pub check_every_hours: u64,
}

impl Default for UpdatesCfg {
    fn default() -> Self {
        Self { check_every_hours: 24 }
    }
}

/// NO `deny_unknown_fields`: deprecated keys (`access_token`, `redact_ips`)
/// may exist in old TOML files; serde ignores them so the file doesn't crash (STATUS #10).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerCfg {
    /// Leave 0.0.0.0 open only on the LAN; don't expose it to the internet (licences).
    pub host: String,
    pub port: u16,
}

impl Default for ServerCfg {
    fn default() -> Self {
        Self {
            host: "0.0.0.0".into(),
            port: 8080,
        }
    }
}

fn default_smb_mount() -> PathBuf {
    PathBuf::from("/mnt/nas")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "backend", rename_all = "lowercase", deny_unknown_fields)]
pub enum StorageCfg {
    /// Local folder (development; an SMB share with a mount may also apply).
    Local { path: PathBuf },
    /// NAS share. `mount`: the folder where the share appears in the system (fstab/systemd
    /// `.mount` is recommended; it can also be mounted at user level with `gio`).
    /// The `host`/`share` info is kept for mounting and as an fstab hint.
    Smb {
        host: String,
        share: String,
        /// The share's local mount point (e.g. `/mnt/nas/models`).
        #[serde(default = "default_smb_mount")]
        mount: PathBuf,
        #[serde(default)]
        subdir: PathBuf,
        username: String,
        #[serde(default, skip_serializing, deserialize_with = "zeroize_secret::deserialize")]
        password: zeroize::Zeroizing<String>,
        #[serde(default)]
        domain: Option<String>,
    },
}

impl Default for StorageCfg {
    fn default() -> Self {
        StorageCfg::Local {
            path: PathBuf::from("./data"),
        }
    }
}

mod zeroize_secret {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, D>(d: D) -> Result<zeroize::Zeroizing<String>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let opt = <Option<String> as Deserialize>::deserialize(d)?;
        Ok(zeroize::Zeroizing::new(opt.unwrap_or_default()))
    }
}

/// NO `deny_unknown_fields`: the deprecated `backup_every` key may exist in old
/// TOML files; serde ignores it (STATUS #10).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DbCfg {
    /// SQLite file. Kept in the storage root (relative) or given as an absolute path.
    /// Not placed on the NAS; the NAS gets periodic backups.
    pub path: Option<PathBuf>,
}

impl Default for DbCfg {
    fn default() -> Self {
        Self { path: None }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UpstreamCfg {
    pub endpoint: String,
    /// For gated repos and higher rate limits; kept only in the local file (0600).
    pub token: Option<String>,
    pub proxy: Option<String>,
    /// User-Agent sent upstream during downloads.
    pub user_agent: String,
    pub timeout_secs: u64,
    /// Single-file download speed limit over parallel connections (0 = unlimited).
    pub max_bandwidth_mbps: u64,
}

impl Default for UpstreamCfg {
    fn default() -> Self {
        Self {
            endpoint: "https://huggingface.co".into(),
            token: None,
            proxy: None,
            user_agent: concat!("CosmicFace/", env!("CARGO_PKG_VERSION"), " (+https://github.com/cosmicface)")
                .to_string(),
            timeout_secs: 30,
            max_bandwidth_mbps: 0,
        }
    }
}

/// NO `deny_unknown_fields`: the deprecated `max_queue_depth` key may exist in
/// old TOML files; serde ignores it (STATUS #10).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct JobsCfg {
    /// How many files to download at once.
    pub concurrency: usize,
    /// Number of parallel connections (segments) for a single file.
    pub segments: usize,
    /// Refresh interval for metadata (info/tree) from upstream.
    pub refresh_secs: u64,
}

impl Default for JobsCfg {
    fn default() -> Self {
        Self {
            concurrency: 2,
            segments: 4,
            refresh_secs: 21600,
        }
    }
}

/// Token enforcement mode on client endpoints (`/api`, `/v2`, `resolve`).
///
/// Stored in TOML under the `auth.require_tokens` key: the new form is `"off" | "lan" | "all"`,
/// the old (bool) form is resolved backwards-compatibly: `true` → `All`, `false` → `Off`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
#[repr(u8)]
pub enum TokenMode {
    /// No token required; anyone on the network can download (default).
    #[default]
    Off = 0,
    /// Only callers from outside the LAN (the internet) must present a token.
    Lan = 1,
    /// Every client must present a token.
    All = 2,
}

impl TokenMode {
    /// Config/JSON values: `"off" | "lan" | "all"` (case-insensitive).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Some(TokenMode::Off),
            "lan" => Some(TokenMode::Lan),
            "all" => Some(TokenMode::All),
            _ => None,
        }
    }

    /// `COSMICFACE_REQUIRE_TOKENS` environment value: `0|off|false` → Off,
    /// `1|all|true` (including legacy `yes|on`) → All, `lan` → Lan.
    pub fn parse_env(s: &str) -> anyhow::Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "no" => Ok(TokenMode::Off),
            "1" | "all" | "true" | "yes" | "on" => Ok(TokenMode::All),
            "lan" => Ok(TokenMode::Lan),
            other => anyhow::bail!(
                "COSMICFACE_REQUIRE_TOKENS invalid: {other:?} (0|off|false, lan, 1|all|true)"
            ),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            TokenMode::Off => "off",
            TokenMode::Lan => "lan",
            TokenMode::All => "all",
        }
    }
}

/// Backwards-compatible deserialization for old bool TOMLs (`require_tokens = true/false`).
impl<'de> Deserialize<'de> for TokenMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct Visitor;
        impl serde::de::Visitor<'_> for Visitor {
            type Value = TokenMode;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("\"off\", \"lan\", \"all\" or the legacy true/false")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<TokenMode, E> {
                TokenMode::parse(v).ok_or_else(|| E::unknown_variant(v, &["off", "lan", "all"]))
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<TokenMode, E> {
                Ok(if v { TokenMode::All } else { TokenMode::Off })
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuthCfg {
    /// Argon2PHC digest of the legacy single-admin password. When the user table is
    /// empty, it is converted to the `admin` user on first startup; afterwards management lives in the panel.
    pub admin_password_hash: Option<String>,
    /// Legacy plain tokens (backwards compatibility). New tokens are created from the panel and stored hashed.
    pub api_tokens: Vec<String>,
    /// Token enforcement mode for `Authorization: Bearer` on client endpoints.
    /// Default `Off`; `Lan` = require a token only from the internet.
    pub require_tokens: TokenMode,
}

impl Serialize for AuthCfg {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("AuthCfg", 3)?;
        st.serialize_field("admin_password_hash", &self.admin_password_hash)?;
        st.serialize_field("api_tokens", &self.api_tokens)?;
        st.serialize_field("require_tokens", self.require_tokens.as_str())?;
        st.end()
    }
}

/// Returns the environment variable if it is non-empty.
fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

impl Config {
    /// Default configuration file paths (the first one found is used).
    pub fn default_paths() -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            v.push(PathBuf::from(xdg).join("cosmicface").join(CONFIG_FILE));
        }
        if let Ok(home) = std::env::var("HOME") {
            v.push(PathBuf::from(home).join(".config").join("cosmicface").join(CONFIG_FILE));
        }
        v.push(PathBuf::from(CONFIG_FILE));
        v
    }

    /// Legacy (LocalFace) paths; configuration/database from before the rename.
    /// If found, they are moved to the new location — the user keeps their settings and downloads.
    pub fn legacy_paths() -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut cfg = Vec::new();
        let mut db = Vec::new();
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            cfg.push(PathBuf::from(xdg).join("localface").join("localface.toml"));
        }
        if let Ok(home) = std::env::var("HOME") {
            cfg.push(PathBuf::from(&home).join(".config").join("localface").join("localface.toml"));
            db.push(PathBuf::from(home).join(".local").join("share").join("localface").join("localface.db"));
        }
        cfg.push(PathBuf::from("localface.toml"));
        (cfg, db)
    }

    /// Loads from the given path or the default paths. Returns defaults if the file is missing.
    pub fn load(path: Option<&Path>) -> anyhow::Result<Config> {
        let mut candidates: Vec<PathBuf> = match path {
            Some(p) => vec![p.to_path_buf()],
            None => Self::default_paths(),
        };
        // Migration: if there is no new path, copy the old configuration to the new location.
        if path.is_none() && candidates.iter().all(|c| !c.is_file()) {
            let (legacy, _) = Self::legacy_paths();
            if let Some(old) = legacy.iter().find(|p| p.is_file()) {
                if let Some(new) = candidates.first() {
                    if let Some(parent) = new.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    match std::fs::copy(old, new) {
                        Ok(_) => {
                            #[cfg(unix)]
                            {
                                use std::os::unix::fs::PermissionsExt;
                                let _ = std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o600));
                            }
                            tracing::info!(from = %old.display(), to = %new.display(), "LocalFace configuration migrated to CosmicFace");
                            candidates.insert(0, new.clone());
                        }
                        Err(e) => tracing::warn!("could not migrate old configuration: {e}"),
                    }
                }
            }
        }
        for c in &candidates {
            if c.is_file() {
                let text = std::fs::read_to_string(c)
                    .map_err(|e| anyhow::anyhow!("could not read {}: {}", c.display(), e))?;
                let cfg: Config = toml::from_str(&text)
                    .map_err(|e| anyhow::anyhow!("could not parse {}: {}", c.display(), e))?;
                cfg.sanity()?;
                tracing::info!(path = %c.display(), "configuration loaded");
                return Ok(cfg);
            }
        }
        if path.is_some() {
            anyhow::bail!("configuration file not found: {}", candidates[0].display());
        }
        Ok(Config::default())
    }

    /// Overrides via environment variables. Used in Docker/Coolify to provide
    /// configuration without a TOML file; given values override the loaded configuration.
    ///
    /// - `COSMICFACE_DATA_DIR` — root of the model/dataset storage
    /// - `COSMICFACE_DB_PATH` — SQLite catalog file
    /// - `COSMICFACE_HOST`, `COSMICFACE_PORT`
    /// - `COSMICFACE_HF_TOKEN` — HF token for gated models
    /// - `COSMICFACE_UPDATE_CHECK_HOURS` — daily update check (0 = disabled)
    /// - `COSMICFACE_REQUIRE_TOKENS` — client token mode: `0|off|false`, `lan`, `1|all|true`
    pub fn apply_env(&mut self) -> anyhow::Result<()> {
        if let Some(v) = env_nonempty("COSMICFACE_DATA_DIR") {
            self.storage = StorageCfg::Local { path: PathBuf::from(v) };
        }
        if let Some(v) = env_nonempty("COSMICFACE_DB_PATH") {
            self.db.path = Some(PathBuf::from(v));
        }
        if let Some(v) = env_nonempty("COSMICFACE_HOST") {
            self.server.host = v;
        }
        if let Some(v) = env_nonempty("COSMICFACE_PORT") {
            self.server.port = v
                .parse()
                .map_err(|_| anyhow::anyhow!("COSMICFACE_PORT invalid: {v}"))?;
        }
        if let Some(v) = env_nonempty("COSMICFACE_HF_TOKEN") {
            self.upstream.token = Some(v);
        }
        if let Some(v) = env_nonempty("COSMICFACE_UPDATE_CHECK_HOURS") {
            self.updates.check_every_hours = v
                .parse()
                .map_err(|_| anyhow::anyhow!("COSMICFACE_UPDATE_CHECK_HOURS invalid: {v}"))?;
        }
        if let Some(v) = env_nonempty("COSMICFACE_REQUIRE_TOKENS") {
            self.auth.require_tokens = TokenMode::parse_env(&v)?;
        }
        self.sanity()
    }

    /// Saves the config to the given path; the file is written with 0600 (it contains tokens).
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        use std::io::Write;
        let text = toml::to_string_pretty(self)?;
        self.sanity()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // 0600 at file creation: the `write`+`chmod` order briefly left it world-readable.
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(path)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Also tighten permissions on a file that already exists.
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn sanity(&self) -> anyhow::Result<()> {
        if self.server.port == 0 {
            anyhow::bail!("server.port cannot be 0");
        }
        anyhow::ensure!(self.jobs.concurrency >= 1, "jobs.concurrency >= 1");
        anyhow::ensure!(self.jobs.segments >= 1, "jobs.segments >= 1");
        if let StorageCfg::Local { path } = &self.storage {
            anyhow::ensure!(!path.as_os_str().is_empty(), "storage.path cannot be empty");
        }
        Ok(())
    }

    /// Storage root: the path for Local, or a temporary local cache folder for Smb (NAS not supported yet).
    pub fn storage_root(&self, base: &Path) -> PathBuf {
        match &self.storage {
            StorageCfg::Local { path } if path.is_absolute() => path.clone(),
            StorageCfg::Local { path } => base.join(path),
            // SMB: the share is used as a folder mounted by the system
            // (`mount`/fstab/systemd or gio; see `storage::smb`).
            StorageCfg::Smb { mount, .. } if mount.is_absolute() => mount.clone(),
            StorageCfg::Smb { mount, .. } => base.join(mount),
        }
    }

    pub fn db_path(&self, root: &Path) -> PathBuf {
        match &self.db.path {
            Some(p) if p.is_absolute() => p.clone(),
            Some(p) => root.join(p),
            None => root.join("_catalog").join("cosmicface.db"),
        }
    }

    /// Timeout as a Duration.
    pub fn upstream_timeout(&self) -> Duration {
        Duration::from_secs(self.upstream.timeout_secs.max(5))
    }

    /// Bandwidth limit in bytes/second.
    pub fn bandwidth_bytes(&self) -> Option<u64> {
        let mbps = self.upstream.max_bandwidth_mbps;
        (mbps > 0).then_some(mbps * 1_000_000 / 8)
    }
}

/// Validates a `--host` argument as an IpAddr (for log redaction).
pub fn parse_bind(host: &str) -> anyhow::Result<IpAddr> {
    Ok(host.parse()?)
}

/// Masks the last part of an IP (for logs).
pub fn redact_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => format!("*.{}.{}", v4.octets()[0], v4.octets()[1]),
        IpAddr::V6(v6) => format!("*::{}", v6.segments()[7]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_off() {
        assert_eq!(Config::default().auth.require_tokens, TokenMode::Off);
    }

    #[test]
    fn token_mode_parse() {
        assert_eq!(TokenMode::parse("off"), Some(TokenMode::Off));
        assert_eq!(TokenMode::parse("LAN"), Some(TokenMode::Lan));
        assert_eq!(TokenMode::parse(" All "), Some(TokenMode::All));
        assert_eq!(TokenMode::parse("belki"), None);
        assert_eq!(TokenMode::Off.as_str(), "off");
        assert_eq!(TokenMode::Lan.as_str(), "lan");
        assert_eq!(TokenMode::All.as_str(), "all");
    }

    #[test]
    fn token_mode_parse_env() {
        for v in ["0", "off", "false", "no", "OFF"] {
            assert_eq!(TokenMode::parse_env(v).unwrap(), TokenMode::Off, "{v}");
        }
        for v in ["1", "all", "true", "yes", "on"] {
            assert_eq!(TokenMode::parse_env(v).unwrap(), TokenMode::All, "{v}");
        }
        assert_eq!(TokenMode::parse_env("lan").unwrap(), TokenMode::Lan);
        assert!(TokenMode::parse_env("yanlis").is_err());
    }

    /// Legacy (LocalFace-era) TOML: dead keys + bool `require_tokens` must not crash.
    #[test]
    fn legacy_toml_still_parses() {
        let text = r#"
[server]
host = "0.0.0.0"
port = 8080
access_token = "olu-anahtar"
redact_ips = true

[db]
backup_every = 3600

[jobs]
concurrency = 2
segments = 4
max_queue_depth = 64

[auth]
require_tokens = true
"#;
        let cfg: Config = toml::from_str(text).unwrap();
        assert_eq!(cfg.auth.require_tokens, TokenMode::All); // legacy true → All
        assert_eq!(cfg.server.port, 8080);
        // On re-write, dead keys and the legacy bool are gone.
        let out = toml::to_string_pretty(&cfg).unwrap();
        assert!(!out.contains("access_token"));
        assert!(!out.contains("redact_ips"));
        assert!(!out.contains("backup_every"));
        assert!(!out.contains("max_queue_depth"));
        assert!(out.contains("require_tokens = \"all\""));
    }

    #[test]
    fn require_tokens_false_and_string_forms() {
        let cfg: Config = toml::from_str("[auth]\nrequire_tokens = false\n").unwrap();
        assert_eq!(cfg.auth.require_tokens, TokenMode::Off);
        let cfg: Config = toml::from_str("[auth]\nrequire_tokens = \"lan\"\n").unwrap();
        assert_eq!(cfg.auth.require_tokens, TokenMode::Lan);
    }
}
