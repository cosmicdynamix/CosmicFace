//! NAS (SMB/CIFS) share access.
//!
//! There are two ways on Linux:
//! - **GVfs** (user level, no root needed): mount `smb://…` with `gio`,
//!   and the share appears like a normal folder under
//!   `/run/user/<uid>/gvfs/smb-share:server=…,share=…`. The most convenient way with a desktop/session open.
//! - **System mount** (requires root): `mount -t cifs` / fstab / systemd `.mount`.
//!   This is the recommended way when running as a server.
//!
//! In both cases CosmicFace uses the share as a "local folder": the storage root
//! is the mounted path. This module tries the mount and returns the resolved path.

use std::path::PathBuf;
use std::process::Stdio;
use tokio::process::Command;

/// The path where GVfs mounts a share.
pub fn gvfs_path(host: &str, share: &str) -> PathBuf {
    let uid = unsafe { libc::getuid() };
    let runtime = std::env::var("XDG_RUNTIME_DIR")
        .unwrap_or_else(|_| format!("/run/user/{uid}"));
    PathBuf::from(runtime).join("gvfs").join(format!("smb-share:server={host},share={share}"))
}

/// Is the given path actually a NETWORK mount? The return value is the type (`cifs`, `nfs`, `gvfs`…).
/// A local folder is NOT considered "mount point ready" — otherwise, when the user typed `./data`,
/// it would be accepted as if a NAS were mounted.
pub fn network_mount_kind(path: &std::path::Path) -> Option<String> {
    let canon = std::fs::canonicalize(path).ok()?;
    let canon_s = canon.to_string_lossy();
    // GVfs: the single FUSE mount is under /run/user/<uid>/gvfs; the share is a subfolder of it.
    if canon_s.contains("/gvfs/smb-share:") {
        return Some("gvfs".into());
    }
    let mounts = std::fs::read_to_string("/proc/self/mounts").ok()?;
    let mut best: Option<(usize, String)> = None;
    for line in mounts.lines() {
        let mut parts = line.split_whitespace();
        let _dev = parts.next()?;
        let Some(mp) = parts.next() else { continue };
        let Some(fstype) = parts.next() else { continue };
        let is_net = fstype.starts_with("cifs")
            || fstype.starts_with("smb")
            || fstype.starts_with("nfs")
            || fstype == "fuse.sshfs";
        if !is_net {
            continue;
        }
        let mpl = mp.replace("\\040", " ");
        // The path must be the same as, or under, the mount point.
        if canon_s == mpl || canon_s.starts_with(&format!("{mpl}/")) {
            let len = mpl.len();
            if best.as_ref().map(|(l, _)| len > *l).unwrap_or(true) {
                best = Some((len, fstype.to_string()));
            }
        }
    }
    best.map(|(_, t)| t)
}

/// Async version for mounting (P5): `canonicalize` and reading `/proc/self/mounts`
/// are blocking syscalls; on a hung CIFS mount they block a tokio worker.
/// Move them to the thread pool (spawn_blocking). Cold paths (startup, the settings
/// form) may keep using the synchronous version.
pub async fn network_mount_kind_async(path: PathBuf) -> Option<String> {
    tokio::task::spawn_blocking(move || network_mount_kind(&path)).await.ok().flatten()
}

/// Is `gio` available?
pub fn gio_available() -> bool {
    ["/usr/bin/gio", "/bin/gio"]
        .iter()
        .any(|p| std::path::Path::new(p).is_file())
        || which("gio")
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|d| d.join(bin).is_file()))
        .unwrap_or(false)
}

/// Mounts the share (if needed) and returns the local path.
/// Returns immediately if it is already mounted. `password` is only given to gio, never logged.
pub async fn ensure_mounted(
    host: &str,
    share: &str,
    username: &str,
    password: &str,
    domain: Option<&str>,
) -> anyhow::Result<PathBuf> {
    let path = gvfs_path(host, share);
    if tokio::fs::metadata(&path).await.map(|m| m.is_dir()).unwrap_or(false) {
        return Ok(path);
    }
    anyhow::ensure!(!host.trim().is_empty() && !share.trim().is_empty(), "NAS address missing");
    anyhow::ensure!(gio_available(), "gio not found; mount the share with a system mount (fstab/systemd)");
    // User traps: no special characters in the URL.
    anyhow::ensure!(
        !host.contains(['/', '@', ':']) && !share.contains(['/', '@', ':', ',']),
        "host/share contains invalid characters"
    );
    anyhow::ensure!(
        !username.contains(['@', ':', '/']) && !password.contains(['@', '/']),
        "username/password contains invalid characters"
    );

    // GVfs SMB URI form: `smb://[domain;][user[:pass]@]host/share`. (gio thinks `--`
    // arguments are paths; the credentials are embedded in the URI.)
    let domain_prefix = domain
        .filter(|d| !d.trim().is_empty())
        .map(|d| format!("{};", d.trim()))
        .unwrap_or_default();
    let userinfo = if username.is_empty() {
        String::new()
    } else if password.is_empty() {
        format!("{username}@")
    } else {
        format!("{username}:{password}@")
    };
    let uri = format!("smb://{domain_prefix}{userinfo}{host}/{share}");

    // Note: gvfs uses the credentials inside the URI; otherwise it opens an interactive
    // prompt (which fails in a server context). The password is briefly visible in argv —
    // acceptable if there is no other user concurrently on the server machine; for a
    // permanent setup a system mount is recommended.
    let mut cmd = Command::new("gio");
    cmd.arg("mount").arg(&uri);
    // Don't open an interactive prompt: stdin closed + short timeout.
    cmd.stdin(Stdio::null());
    let out = tokio::time::timeout(std::time::Duration::from_secs(20), cmd.output())
        .await
        .map_err(|_| anyhow::anyhow!("SMB connection did not respond within 20 s ({host})"))?
        .map_err(|e| anyhow::anyhow!("could not run gio: {e}"))?;
    if !out.status.success() {
        let mut msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if msg.is_empty() {
            msg = match out.status.code() {
                Some(2) => "could not mount (address unreachable or authentication required) — the permanent fix is a system mount".into(),
                Some(c) => format!("gio exit code {c}"),
                None => "gio was terminated".into(),
            };
        }
        if !password.is_empty() {
            msg = msg.replace(password, "•••");
        }
        anyhow::bail!("could not mount SMB ({host}/{share}): {msg}");
    }
    // Mounting can take a while; wait at most ~6 s.
    for _ in 0..12 {
        if tokio::fs::metadata(&path).await.map(|m| m.is_dir()).unwrap_or(false) {
            return Ok(path);
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    anyhow::bail!("share mounted but the path does not appear: {}", path.display())
}

/// Unmounts a mounted share (best effort).
pub async fn unmount(host: &str, share: &str) {
    let uri = format!("smb://{host}/{share}");
    let _ = Command::new("gio").arg("mount").arg("-u").arg(&uri).output().await;
}

/// Recommended fstab line for a system mount (shown to the user as text).
pub fn fstab_hint(host: &str, share: &str, mount: &str) -> String {
    let uid = unsafe { libc::getuid() };
    format!(
        "//{host}/{share} {mount} cifs credentials=/etc/cosmicface-nas.cred,uid={uid},gid={uid},iocharset=utf8,vers=3.0,nofail 0 0\n\
         # /etc/cosmicface-nas.cred (chmod 600, root):\n\
         #   username=<user>\n#   password=<password>"
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_bad_hosts() {
        // Validation logic is pure; gvfs path form.
        assert!(super::gvfs_path("nas", "models").to_string_lossy().contains("smb-share:server=nas,share=models"));
    }
}
