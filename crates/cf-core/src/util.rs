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

// ------------------------------------------------------------- model file versions
//
// A multi-quant GGUF repo holds dozens of versions (Q4_K_M, Q6_K, bf16, …) and the
// user downloads only some of them, so "107 / 208 files" reads like a broken
// download. `variant_of` names the version a file belongs to; the catalog groups
// the files of a repo by it (`Catalog::repo_variants`) and the card shows a chip
// per version that is already on disk.

/// Case-insensitive "ends with `.<ext>`" (the JS `/\.ext$/i` test on a file name).
fn ends_with_dot_ext(name: &str, ext: &str) -> bool {
    let (n, e) = (name.as_bytes(), ext.as_bytes());
    n.len() >= e.len() + 1 && n[n.len() - e.len() - 1] == b'.' && n[n.len() - e.len()..].eq_ignore_ascii_case(e)
}

/// Drops a trailing `.<ext>` (case-insensitive); the name itself when it has none.
fn strip_dot_ext<'a>(name: &'a str, ext: &str) -> &'a str {
    if ends_with_dot_ext(name, ext) {
        &name[..name.len() - ext.len() - 1]
    } else {
        name
    }
}

/// Removes the trailing shard suffix `-00001-of-00002` (the JS `-\d{5}-of-\d{5}$`).
fn strip_shard<'a>(s: &'a str) -> &'a str {
    const SHARD: usize = 15; // "-" + 5 digits + "-of-" + 5 digits
    let b = s.as_bytes();
    if b.len() >= SHARD {
        let t = &b[b.len() - SHARD..];
        if t[0] == b'-'
            && t[1..6].iter().all(u8::is_ascii_digit)
            && t[6] == b'-'
            && t[7..10].eq_ignore_ascii_case(b"of-")
            && t[10..15].iter().all(u8::is_ascii_digit)
        {
            return &s[..s.len() - SHARD];
        }
    }
    s
}

/// Case-insensitive literal at `s[at..]`.
fn lit_at(s: &[u8], at: usize, lit: &[u8]) -> bool {
    s.len() >= at + lit.len() && s[at..at + lit.len()].eq_ignore_ascii_case(lit)
}

/// The separator that may precede a quant token: `-`, `_` or `.`.
fn is_sep(b: u8) -> bool {
    matches!(b, b'-' | b'_' | b'.')
}

/// `I?Q\d+(_[A-Z0-9]+)*` at `at`, consumed to the end of `s` (`Some(end)` / `None`).
///
/// A `_` without letters/digits after it ends the match early, which cannot reach
/// the end of the stem, so the whole alternative fails (same as the regex backtracking).
fn quant_gguf_at(s: &[u8], at: usize) -> Option<usize> {
    let mut k = at;
    if lit_at(s, k, b"I") {
        k += 1;
    }
    if !lit_at(s, k, b"Q") {
        return None;
    }
    k += 1;
    let digits = k;
    while k < s.len() && s[k].is_ascii_digit() {
        k += 1;
    }
    if k == digits {
        return None; // `\d+`
    }
    while k < s.len() && s[k] == b'_' {
        let first = k + 1;
        let mut m = first;
        while m < s.len() && s[m].is_ascii_alphanumeric() {
            m += 1;
        }
        if m == first {
            return None; // `_[A-Z0-9]+`
        }
        k = m;
    }
    (k == s.len()).then_some(k)
}

/// One of the fixed quant spellings at `at`, consumed to the end of `s`.
fn quant_token_at(s: &[u8], at: usize) -> Option<usize> {
    // I?Q\d+(_[A-Z0-9]+)*
    if let Some(e) = quant_gguf_at(s, at) {
        return Some(e);
    }
    // TQ\d_\d
    if lit_at(s, at, b"TQ") && at + 5 == s.len() && s[at + 2].is_ascii_digit() && s[at + 3] == b'_' && s[at + 4].is_ascii_digit() {
        return Some(at + 5);
    }
    // BF16 | F16 | F32 | FP16 | FP8
    for lit in [&b"BF16"[..], &b"F16"[..], &b"F32"[..], &b"FP16"[..], &b"FP8"[..]] {
        if lit_at(s, at, lit) && at + lit.len() == s.len() {
            return Some(at + lit.len());
        }
    }
    // MXFP\d(?:_MOE)?
    if lit_at(s, at, b"MXFP") && at + 4 < s.len() && s[at + 4].is_ascii_digit() {
        let e = at + 5;
        if e == s.len() || (lit_at(s, e, b"_MOE") && e + 4 == s.len()) {
            return Some(if e == s.len() { e } else { e + 4 });
        }
    }
    None
}

/// `(?:UD-)?(?:…)$` at `at`: the optional `UD-` first, as in the regex.
fn quant_alt_at(s: &[u8], at: usize) -> Option<usize> {
    if lit_at(s, at, b"UD-") {
        if let Some(e) = quant_token_at(s, at + 3) {
            return Some(e);
        }
    }
    quant_token_at(s, at)
}

/// Leftmost match of `(?:^|[-_.])(<token>)$` in `stem`, uppercased (the JS capture).
///
/// Byte scanning is safe here: every ASCII byte of a valid UTF-8 string sits on a
/// character boundary, and the tokens/separators are ASCII, so a match can neither
/// start nor end in the middle of a multi-byte character.
fn quant_in(stem: &str) -> Option<String> {
    let s = stem.as_bytes();
    (0..s.len())
        .filter(|i| *i == 0 || is_sep(s[i - 1]))
        .find_map(|i| {
            let end = quant_alt_at(s, i)?;
            // `i`/`end` always sit on character boundaries (the tokens are ASCII), so the
            // slice is valid UTF-8; `get` only keeps a pathological input from panicking.
            stem.get(i..end).map(str::to_ascii_uppercase)
        })
}

/// The version (GGUF quant or safetensors sub-folder) a repo file belongs to.
///
/// Rust port of `quantOf` in `crates/cf-web/assets/app.js`, extended for safetensors:
/// - `*.gguf`: `mmproj*` → `mmproj`; otherwise the quant token at the end of the name
///   stem (shard suffix removed), uppercased. When the stem carries no token, the
///   parent directory is tried (`q4_k_m/model.gguf` → `Q4_K_M`); if that fails too,
///   the stem itself is the version.
/// - `*.safetensors`: the parent directory (`fp8/model-00001.safetensors` → `fp8`),
///   or `safetensors` for a file at the repo root.
/// - everything else (json, md, txt, png, `*.safetensors.index.json`, …) → `None`.
///
/// The token pattern is the JS regex
/// `(?:^|[-_.])((?:UD-)?(?:I?Q\d+(?:_[A-Z0-9]+)*|TQ\d_\d|BF16|F16|F32|FP16|FP8|MXFP\d(?:_MOE)?))$`,
/// matched case-insensitively by hand: the `regex` crate is not a dependency of
/// cf-core and one call site does not justify adding it.
pub fn variant_of(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let base = parts.last().copied().unwrap_or("");
    let parent = if parts.len() > 1 { parts[parts.len() - 2] } else { "" };

    if ends_with_dot_ext(base, "gguf") {
        if lit_at(base.as_bytes(), 0, b"mmproj") {
            return Some("mmproj".to_string());
        }
        let stem = strip_shard(strip_dot_ext(base, "gguf"));
        if let Some(q) = quant_in(stem) {
            return Some(q);
        }
        if !parent.is_empty() {
            if let Some(q) = quant_in(&format!("-{parent}")) {
                return Some(q);
            }
        }
        return Some(stem.to_string());
    }

    if ends_with_dot_ext(base, "safetensors") {
        return Some(if parent.is_empty() { "safetensors".to_string() } else { parent.to_string() });
    }

    None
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

    // ---- model file versions (variant_of / quantOf)

    #[test]
    fn variants_gguf() {
        // Shard suffix removed, the quant token at the end of the stem.
        assert_eq!(variant_of("Qwen4-35B-A3B-Uncensored-AD-Q4_K_M-00001-of-00002.gguf").as_deref(), Some("Q4_K_M"));
        // mmproj wins over everything else in the name.
        assert_eq!(variant_of("mmproj-Qwen4-35B-A3B-BF16.gguf").as_deref(), Some("mmproj"));
        // The `UD-` prefix is part of the token.
        assert_eq!(variant_of("x-UD-Q2_K_XL.gguf").as_deref(), Some("UD-Q2_K_XL"));
        // Lower-case spelling in the file name → upper-case token.
        assert_eq!(variant_of("llama-3.2-1b-it-q4_k_m.gguf").as_deref(), Some("Q4_K_M"));
        // Fixed spellings and the MXFP family.
        for (p, want) in [
            ("m-bf16.gguf", "BF16"),
            ("m-f16.gguf", "F16"),
            ("m-f32.gguf", "F32"),
            ("m-fp16.gguf", "FP16"),
            ("m-fp8.gguf", "FP8"),
            ("m-iq4_xs.gguf", "IQ4_XS"),
            ("m-tq1_1.gguf", "TQ1_1"),
            ("m-mxfp4.gguf", "MXFP4"),
            ("m-mxfp4_moe.gguf", "MXFP4_MOE"),
            ("m-UD-TQ1_1.gguf", "UD-TQ1_1"),
        ] {
            assert_eq!(variant_of(p).as_deref(), Some(want), "{p}");
        }
        // No token in the stem → the stem itself; the parent directory is the fallback.
        assert_eq!(variant_of("some-model.gguf").as_deref(), Some("some-model"));
        assert_eq!(variant_of("q4_k_m/some-model.gguf").as_deref(), Some("Q4_K_M"));
        // Case-insensitive extension.
        assert_eq!(variant_of("m-Q8_0.GGUF").as_deref(), Some("Q8_0"));
    }

    #[test]
    fn variants_safetensors() {
        // Sub-folder name; the shard suffix is irrelevant here.
        assert_eq!(variant_of("bf16/model-00001-of-00022.safetensors").as_deref(), Some("bf16"));
        assert_eq!(variant_of("fp8/model-00001-of-00033.safetensors").as_deref(), Some("fp8"));
        // The closest parent directory, however deep the file sits.
        assert_eq!(variant_of("quantized/bf16/model.safetensors").as_deref(), Some("bf16"));
        // Repo root.
        assert_eq!(variant_of("model.safetensors").as_deref(), Some("safetensors"));
        assert_eq!(variant_of("/model.safetensors").as_deref(), Some("safetensors"));
    }

    #[test]
    fn variants_other_files() {
        // Side files are not a version: no chip for them.
        assert_eq!(variant_of("config.json"), None);
        assert_eq!(variant_of("nvfp4/model.safetensors.index.json"), None);
        assert_eq!(variant_of("README.md"), None);
        assert_eq!(variant_of("tokenizer.txt"), None);
        assert_eq!(variant_of("picture.png"), None);
        assert_eq!(variant_of(""), None);
    }
}
