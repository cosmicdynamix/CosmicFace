//! Small helpers: glob matching, size formatting, slug validation.

use std::path::Path;

/// Numeric fields from the HF tree API can be very large; treat values that don't fit in u64 as 0.
pub fn json_u64(v: &serde_json::Value, key: &str) -> u64 {
    v.get(key)
        .and_then(|x| x.as_u64())
        .unwrap_or(0)
}

/// Simple glob: `*` and `?`, case-insensitive. `**` works across path segments.
///
/// Examples: `*.gguf`, `*Q4_K_M*`, `**/*.safetensors`, `Llama*`
///
/// The pattern is user input (`dash/queue` body); its length and star count
/// are limited, and matching runs in linear time (no exponential backtracking → no DoS).
pub fn glob_match(pattern: &str, candidate: &str) -> bool {
    if pattern.len() > 256 || pattern.bytes().filter(|b| *b == b'*').count() > 64 {
        return false;
    }
    let pat: Vec<char> = pattern.chars().flat_map(|c| c.to_lowercase()).collect();
    let cand: Vec<char> = candidate.chars().flat_map(|c| c.to_lowercase()).collect();
    gm(&pat, &cand)
}

/// Classic single-pass glob: remembers the last star's position, bounded by O(pattern × candidate).
/// The previous recursive version was exponential for patterns with multiple `*`.
fn gm(p: &[char], c: &[char]) -> bool {
    let (mut pi, mut ci) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_ci = 0usize;
    while ci < c.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == c[ci]) {
            pi += 1;
            ci += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            star_ci = ci;
            pi += 1;
        } else if let Some(s) = star {
            // Go back to the last star and extend what it consumed by one character.
            pi = s + 1;
            star_ci += 1;
            ci = star_ci;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Revision name validator: the revision name is embedded in the filesystem path
/// (`snapshots/{rev}/manifest.json`), so only safe segments are allowed.
///
/// Accept: `main`, commit shas, branches like `v1.0.0`, `feature/x`.
/// Reject: empty, `.`/`..` segments, control characters other than the path separator, `\\`, absolute paths.
pub fn valid_rev(rev: &str) -> bool {
    if rev.is_empty() || rev.len() > 128 {
        return false;
    }
    rev.split('/').all(|seg| {
        !seg.is_empty()
            && seg != "."
            && seg != ".."
            && seg.len() <= 64
            && seg.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// Human-readable size like `4.7 GiB`, `135 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{} {}", bytes, UNITS[0])
    } else {
        format!("{v:.2} {}", UNITS[i])
    }
}

/// Repo name validation: `org/name` or a single segment. Closed to path traversal.
pub fn valid_repo(repo: &str) -> bool {
    !repo.is_empty()
        && repo.len() <= 200
        && !repo.contains("..")
        && !repo.contains("//")
        && repo
            .split('/')
            .all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c)))
}

/// Normalizes a file path (traversal-protected, `/` separated).
/// HF org/namespace validator: letters, digits, `-`, `_`, `.`; at most 96 characters.
/// Used on the `/models/{org}` route; an invalid org gets a 404. Closed to path
/// traversal (`.`/`..` rejected; the character set already excludes `/` and `%`).
pub fn valid_org(org: &str) -> bool {
    !org.is_empty()
        && org.len() <= 96
        && org != "."
        && org != ".."
        && org.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn clean_rel(path: &str) -> Option<String> {
    let mut out = String::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => return None,
            s => {
                if !out.is_empty() {
                    out.push('/');
                }
                out.push_str(s);
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Returns a file name's extension (without the dot).
pub fn ext(path: &str) -> String {
    Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob_match("*.gguf", "model-Q4_K_M.gguf"));
        assert!(glob_match("*q4_k_m*", "MODEL-Q4_K_M.gguf"));
        assert!(glob_match("**/*.safetensors", "sub/dir/model.safetensors"));
        assert!(!glob_match("*.gguf", "model.safetensors"));
        assert!(glob_match("*IQ4_XS*", "Qwen3-UD-IQ4_XS-00001-of-00004.gguf"));
        assert!(glob_match("*.json", "config.json"));
        // '*' crosses segment boundaries (simplified glob): "*.json" matches "dir/config.json".
        assert!(glob_match("*.json", "dir/config.json"));
        assert!(glob_match("**/*.json", "dir/sub/config.json"));
        // Exponential backtracking regression: this pattern would run effectively forever in the old version.
        let evil = format!("*{}x", "a*".repeat(40));
        assert!(!glob_match(&evil, &"a".repeat(500)));
        assert!(glob_match(&evil, &format!("{}x", "a".repeat(500))));
        // An overly long pattern is rejected as user input.
        assert!(!glob_match(&"*".repeat(300), "x"));
    }

    #[test]
    fn revs() {
        assert!(valid_rev("main"));
        assert!(valid_rev("0123456789abcdef0123456789abcdef01234567"));
        assert!(valid_rev("v1.0.0"));
        assert!(valid_rev("feature/foo_bar-baz"));
        assert!(!valid_rev(""));
        assert!(!valid_rev(".."));
        assert!(!valid_rev("../.."));
        assert!(!valid_rev("..%2F..%2Fetc"));
        assert!(!valid_rev("a/../b"));
        assert!(!valid_rev("/etc"));
        assert!(!valid_rev("a\\b"));
        assert!(!valid_rev("a\0b"));
        assert!(!valid_rev("a//b"));
    }

    #[test]
    fn repos() {
        assert!(valid_repo("unsloth/Llama-3.2-1B-Instruct-GGUF"));
        assert!(valid_repo("model"));
        assert!(!valid_repo("../etc"));
        assert!(!valid_repo("a/../b"));
        assert!(!valid_repo(""));
    }

    #[test]
    fn orgs() {
        assert!(valid_org("google"));
        assert!(valid_org("Qwen"));
        assert!(valid_org("deepseek-ai"));
        assert!(valid_org("HuggingFaceTB"));
        assert!(valid_org("a_b-c.d"));
        assert!(valid_org(&"x".repeat(96)));
        assert!(!valid_org(&"x".repeat(97)));
        assert!(!valid_org(""));
        assert!(!valid_org("."));
        assert!(!valid_org(".."));
        assert!(!valid_org("../etc"));
        assert!(!valid_org("or/g"));
        assert!(!valid_org("org name"));
        assert!(!valid_org("org+plus"));
        assert!(!valid_org("türkçe")); // ASCII letters/digits only
    }

    #[test]
    fn clean() {
        // clean_rel rejects paths containing ".." (path traversal protection).
        assert_eq!(clean_rel("a//b/../c"), None);
        assert_eq!(clean_rel("../x"), None);
        assert_eq!(clean_rel("/x"), Some("x".into()));
        assert_eq!(clean_rel("a/b/c"), Some("a/b/c".into()));
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1536), "1.50 KiB");
    }
}
