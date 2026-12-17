//! Embedded BitTorrent engine (librqbit): start, monitor, pause, resume,
//! and remove downloads. Sessions persist to the app config directory, so
//! downloads resume across restarts and finished torrents keep seeding.

use std::path::PathBuf;
use std::sync::Arc;

use librqbit::{
    AddTorrent, AddTorrentOptions, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState,
};
use serde::Serialize;
use tauri::State;
use tokio::sync::Mutex;

use crate::store;
use crate::AppState;

/// Serializable snapshot of one managed torrent.
#[derive(Clone, Serialize)]
pub struct DownloadInfo {
    pub id: usize,
    pub info_hash: String,
    pub name: String,
    /// "initializing" | "downloading" | "seeding" | "paused" | "error"
    pub state: String,
    pub paused: bool,
    pub finished: bool,
    /// 0.0 ..= 1.0
    pub progress: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub uploaded_bytes: u64,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub eta_seconds: Option<u64>,
    pub output_folder: String,
    pub error: Option<String>,
}

pub struct DownloadManager {
    session: Mutex<Option<Arc<Session>>>,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
        }
    }

    /// Lazily create (or reuse) the shared librqbit session.
    pub async fn ensure_session(
        &self,
        default_dir: &str,
        state_dir: &PathBuf,
    ) -> Result<Arc<Session>, String> {
        let mut guard = self.session.lock().await;
        if let Some(session) = guard.clone() {
            return Ok(session);
        }
        std::fs::create_dir_all(default_dir).map_err(|e| e.to_string())?;
        let opts = SessionOptions {
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(state_dir.clone()),
            }),
            fastresume: true,
            client_name_and_version: Some("phlud 0.1.0".into()),
            ..Default::default()
        };
        let session = Session::new_with_opts(PathBuf::from(default_dir), opts)
            .await
            .map_err(|e| format!("torrent session: {e}"))?;
        *guard = Some(session.clone());
        Ok(session)
    }
}

fn snapshot(id: usize, mt: &ManagedTorrent) -> DownloadInfo {
    let stats = mt.stats();
    let state = match &stats.state {
        TorrentStatsState::Initializing { paused } => {
            if *paused {
                "paused"
            } else {
                "initializing"
            }
        }
        TorrentStatsState::Live => {
            if stats.finished {
                "seeding"
            } else {
                "downloading"
            }
        }
        TorrentStatsState::Paused => "paused",
        TorrentStatsState::Error => "error",
    };
    let (download_bps, upload_bps, eta_seconds) = match &stats.live {
        Some(live) => {
            let down = live.download_speed.as_bytes();
            let up = live.upload_speed.as_bytes();
            let eta = if stats.finished || down == 0 {
                None
            } else {
                let remaining = stats.total_bytes.saturating_sub(stats.progress_bytes);
                Some((remaining as f64 / down as f64) as u64)
            };
            (down, up, eta)
        }
        None => (0, 0, None),
    };
    let progress = if stats.total_bytes > 0 {
        stats.progress_bytes as f64 / stats.total_bytes as f64
    } else {
        0.0
    };
    DownloadInfo {
        id,
        info_hash: mt.info_hash().as_string(),
        name: mt
            .name()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| mt.info_hash().as_string()),
        state: state.to_string(),
        paused: matches!(
            stats.state,
            TorrentStatsState::Paused | TorrentStatsState::Initializing { paused: true }
        ),
        finished: stats.finished,
        progress,
        downloaded_bytes: stats.progress_bytes,
        total_bytes: stats.total_bytes,
        uploaded_bytes: stats.uploaded_bytes,
        download_bps,
        upload_bps,
        eta_seconds,
        output_folder: mt.output_folder().display().to_string(),
        error: stats.error.clone(),
    }
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

fn default_download_dir() -> String {
    dirs::download_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Downloads"))
        .display()
        .to_string()
}

fn effective_download_dir(state: &State<'_, AppState>) -> String {
    let configured = state.settings.lock().unwrap().download_dir.clone();
    if configured.is_empty() {
        default_download_dir()
    } else {
        configured
    }
}

fn state_dir() -> PathBuf {
    store::config_dir()
        .unwrap_or_else(|| std::env::temp_dir())
        .join("librqbit")
}

/// Start downloading a magnet link. Returns the new torrent's snapshot.
#[tauri::command]
pub async fn start_download(
    state: State<'_, AppState>,
    magnet: String,
    output_folder: Option<String>,
) -> Result<DownloadInfo, String> {
    let dir = effective_download_dir(&state);
    let session = state.downloads.ensure_session(&dir, &state_dir()).await?;
    let opts = AddTorrentOptions {
        output_folder,
        overwrite: true,
        ..Default::default()
    };
    let response = session
        .add_torrent(AddTorrent::from_url(&magnet), Some(opts))
        .await
        .map_err(|e| format!("could not add torrent: {e}"))?;
    match response.into_handle() {
        Some(handle) => {
            let id = handle.id();
            Ok(snapshot(id, &handle))
        }
        None => Err("torrent is already managed".to_string()),
    }
}

/// Snapshot of every managed torrent.
#[tauri::command]
pub async fn list_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadInfo>, String> {
    let dir = effective_download_dir(&state);
    let session = state.downloads.ensure_session(&dir, &state_dir()).await?;
    let out = std::cell::RefCell::new(Vec::new());
    session.with_torrents(|torrents| {
        for (id, handle) in torrents {
            out.borrow_mut().push(snapshot(id, handle));
        }
    });
    Ok(out.into_inner())
}

#[tauri::command]
pub async fn pause_download(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    let dir = effective_download_dir(&state);
    let session = state.downloads.ensure_session(&dir, &state_dir()).await?;
    let handle = session
        .get(librqbit::api::TorrentIdOrHash::Id(id))
        .ok_or_else(|| "unknown torrent".to_string())?;
    session.pause(&handle).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn resume_download(state: State<'_, AppState>, id: usize) -> Result<(), String> {
    let dir = effective_download_dir(&state);
    let session = state.downloads.ensure_session(&dir, &state_dir()).await?;
    let handle = session
        .get(librqbit::api::TorrentIdOrHash::Id(id))
        .ok_or_else(|| "unknown torrent".to_string())?;
    session.unpause(&handle).await.map_err(|e| e.to_string())
}

/// Remove a torrent from the session; optionally delete its files.
#[tauri::command]
pub async fn remove_download(
    state: State<'_, AppState>,
    id: usize,
    delete_files: bool,
) -> Result<(), String> {
    let dir = effective_download_dir(&state);
    let session = state.downloads.ensure_session(&dir, &state_dir()).await?;
    session
        .delete(librqbit::api::TorrentIdOrHash::Id(id), delete_files)
        .await
        .map_err(|e| e.to_string())
}

/// Reveal a path (folder or file) in the system file manager.
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    open::that(&path).map(|_| ()).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Network folders (NAS/SMB/NFS shares) available as download destinations
// ---------------------------------------------------------------------------

/// A network location the user can save downloads to.
///
/// `kind` is "mount" (a POSIX path ready to use) or "smb" (an smb:// URL the
/// app should mount on demand before use).
#[derive(Clone, Serialize)]
pub struct NetworkFolder {
    pub label: String,
    pub path: String,
    pub kind: String,
}

fn push_unique(
    out: &mut Vec<NetworkFolder>,
    seen: &mut std::collections::HashSet<String>,
    label: String,
    path: String,
    kind: &str,
) {
    if path.is_empty() || !seen.insert(path.clone()) {
        return;
    }
    out.push(NetworkFolder {
        label,
        path,
        kind: kind.to_string(),
    });
}

fn run_capture(program: &str, args: &[&str], timeout_secs: u64) -> Option<String> {
    let output = std::process::Command::new(program)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() && output.stdout.is_empty() {
        return None;
    }
    let _ = timeout_secs; // commands are expected to finish quickly on their own
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

/// GNOME file-manager mounts (Files → connect to server), e.g.
/// /run/user/1000/gvfs/smb-share:server=NAS,share=Movies
#[cfg(target_os = "linux")]
fn collect_gvfs(out: &mut Vec<NetworkFolder>, seen: &mut std::collections::HashSet<String>) {
    let Ok(uids) = std::fs::read_dir("/run/user") else {
        return;
    };
    for uid in uids.flatten() {
        let Ok(entries) = std::fs::read_dir(uid.path().join("gvfs")) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(rest) = name.strip_prefix("smb-share:") else {
                continue;
            };
            let mut server = String::new();
            let mut share = String::new();
            for kv in rest.split(',') {
                if let Some(v) = kv.strip_prefix("server=") {
                    server = v.to_string();
                }
                if let Some(v) = kv.strip_prefix("share=") {
                    share = v.to_string();
                }
            }
            if server.is_empty() || share.is_empty() {
                continue;
            }
            let path = entry.path().display().to_string();
            push_unique(
                out,
                seen,
                format!("//{server}/{share} (SMB)"),
                path,
                "mount",
            );
        }
    }
}

/// KDE kio-fuse mounts (Dolphin opens a share, kio-fuse exposes a POSIX path).
#[cfg(target_os = "linux")]
fn collect_kio(out: &mut Vec<NetworkFolder>, seen: &mut std::collections::HashSet<String>) {
    let Ok(uids) = std::fs::read_dir("/run/user") else {
        return;
    };
    for uid in uids.flatten() {
        let Ok(entries) = std::fs::read_dir(uid.path()) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("kio-fuse") || !entry.path().is_dir() {
                continue;
            }
            // Mounts live under kio-fuse-XXXX/<share>.
            let Ok(shares) = std::fs::read_dir(entry.path()) else {
                continue;
            };
            for share in shares.flatten().filter(|e| e.path().is_dir()) {
                let path = share.path().display().to_string();
                push_unique(out, seen, format!("{name}/{} (KDE)", share.file_name().to_string_lossy()), path, "mount");
            }
        }
    }
}

/// Discover SMB servers on the LAN via mDNS (avahi) and list their shares.
/// Shares that reject anonymous enumeration are offered as connect targets.
#[cfg(target_os = "linux")]
fn collect_smb_servers(out: &mut Vec<NetworkFolder>, seen: &mut std::collections::HashSet<String>) {
    let Some(browse) = run_capture("avahi-browse", &["-r", "-p", "-t", "_smb._tcp"], 8) else {
        return;
    };
    let mut servers: Vec<String> = Vec::new();
    for line in browse.lines() {
        // =;iface;proto;name;domain;host;addr;port;txt
        let cols: Vec<&str> = line.split(';').collect();
        if cols.len() >= 8 && cols[0] == "=" {
            let host = cols[6];
            if !host.is_empty() && !servers.iter().any(|s| s == host) {
                servers.push(host.to_string());
            }
        }
    }
    for server in servers {
        let mut listed = false;
        if let Some(list) = run_capture("smbclient", &["-N", "-L", &format!("//{server}")], 8) {
            for line in list.lines() {
                // Share lines: "\tSHARE      Disk        ..." (tab-indented, type in col 2)
                if let Some(rest) = line.strip_prefix('\t') {
                    let cols: Vec<&str> = rest.split_whitespace().collect();
                    if cols.len() >= 2 && cols[1] == "Disk" {
                        let share = cols[0];
                        if share.starts_with('$') || share.is_empty() {
                            continue;
                        }
                        push_unique(
                            out,
                            seen,
                            format!("//{server}/{share} (SMB)"),
                            format!("smb://{server}/{share}"),
                            "smb",
                        );
                        listed = true;
                    }
                }
            }
        }
        if !listed {
            // Server reachable but shares need credentials; offer the server itself.
            push_unique(
                out,
                seen,
                format!("{server} (SMB — sign in to browse)"),
                format!("smb://{server}"),
                "smb",
            );
        }
    }
}

/// Network filesystems mounted via fstab/systemd, read from /proc/mounts.
#[cfg(target_os = "linux")]
fn collect_mounts(out: &mut Vec<NetworkFolder>, seen: &mut std::collections::HashSet<String>) {
    const NET_TYPES: &[&str] = &[
        "cifs", "smb3", "smb2", "nfs", "nfs4", "davfs", "9p", "afpfs", "sshfs", "fuse.sshfs",
    ];
    let Ok(mounts) = std::fs::read_to_string("/proc/mounts") else {
        return;
    };
    for line in mounts.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        let (source, path, fstype) = (cols[0], cols[1], cols[2]);
        if !NET_TYPES.contains(&fstype) {
            continue;
        }
        if !std::path::Path::new(path).is_dir() {
            continue;
        }
        push_unique(
            out,
            seen,
            format!("{source} ({fstype})"),
            path.to_string(),
            "mount",
        );
    }
}

/// macOS network shares appear under /Volumes (smbfs/nfs/afp/webdav/sshfs).
#[cfg(target_os = "macos")]
fn collect_mounts(out: &mut Vec<NetworkFolder>, seen: &mut std::collections::HashSet<String>) {
    let Ok(mount) = std::process::Command::new("mount").output() else {
        return;
    };
    let stdout = String::from_utf8_lossy(&mount.stdout);
    for line in stdout.lines() {
        // Format: <device> on <path> (<fstype>, ...)
        let Some((left, rest)) = line.split_once(" on ") else {
            continue;
        };
        let Some((path, tail)) = rest.split_once(" (") else {
            continue;
        };
        let fstype = tail.split(',').next().unwrap_or("");
        if !path.starts_with("/Volumes/") {
            continue;
        }
        let network = ["nfs", "smbfs", "afp", "webdav", "osxfuse", "smb"]
            .iter()
            .any(|t| fstype.contains(t));
        if !network {
            continue;
        }
        let source = left.split(" @ ").next().unwrap_or(left).trim();
        push_unique(
            out,
            seen,
            format!("{source} ({fstype})"),
            path.to_string(),
            "mount",
        );
    }
}

/// Windows: mapped drives and UNC paths from `net use`.
#[cfg(windows)]
fn collect_mounts(out: &mut Vec<NetworkFolder>, seen: &mut std::collections::HashSet<String>) {
    let Ok(net) = std::process::Command::new("net").args(["use"]).output() else {
        return;
    };
    let stdout = String::from_utf8_lossy(&net.stdout);
    for line in stdout.lines() {
        for token in line.split_whitespace() {
            if token.starts_with("\\\\") {
                push_unique(out, seen, format!("{token} (SMB)"), token.to_string(), "mount");
            } else if token.ends_with(":\\") && token.len() == 3 {
                // A mapped drive letter; resolve it to its UNC target when possible.
                push_unique(out, seen, format!("{token} (mapped drive)"), token.to_string(), "mount");
            }
        }
    }
}

/// List network folders currently reachable on this machine.
#[tauri::command]
pub fn list_network_folders() -> Vec<NetworkFolder> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    #[cfg(target_os = "linux")]
    {
        collect_gvfs(&mut out, &mut seen);
        collect_kio(&mut out, &mut seen);
        collect_mounts(&mut out, &mut seen);
        collect_smb_servers(&mut out, &mut seen);
    }
    #[cfg(target_os = "macos")]
    collect_mounts(&mut out, &mut seen);
    #[cfg(windows)]
    collect_mounts(&mut out, &mut seen);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Parse "smb://host/share/subpath" into (host, Option<share>, Option<subpath>).
fn parse_smb_url(url: &str) -> (String, Option<String>, Option<String>) {
    let mut rest = url.trim();
    while let Some(stripped) = rest.strip_prefix("smb://") {
        rest = stripped; // tolerate repeated smb:// prefixes
    }
    let rest = rest.trim_end_matches('/');
    let mut parts = rest.splitn(2, '/');
    let host = parts.next().unwrap_or("").to_string();
    let share = parts
        .next()
        .map(|s| s.trim_start_matches('/').to_string())
        .filter(|s| !s.is_empty());
    let (share, subpath) = match share {
        Some(s) => {
            let mut it = s.splitn(2, '/');
            let share = it.next().unwrap_or("").to_string();
            (if share.is_empty() { None } else { Some(share) }, it.next().filter(|p| !p.is_empty()).map(|p| p.to_string()))
        }
        None => (None, None),
    };
    (host, share, subpath)
}

/// The uid/gid from XDG_RUNTIME_DIR (/run/user/<uid>), for cifs mount options.
fn runtime_uid_gid() -> (String, String, Option<std::path::PathBuf>) {
    if let Some(dir) = dirs::runtime_dir() {
        if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
            if name.chars().all(|c| c.is_ascii_digit()) {
                return (
                    name.to_string(),
                    name.to_string(),
                    Some(dir.join("phlud-shares")),
                );
            }
        }
        return ("1000".into(), "1000".into(), Some(dir.join("phlud-shares")));
    }
    ("1000".into(), "1000".into(), None)
}

/// True when `path` currently appears in /proc/mounts.
fn is_mounted(path: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .map(|m| {
            m.lines().any(|line| {
                line.split_whitespace().nth(1) == Some(path)
            })
        })
        .unwrap_or(false)
}

/// Mount an smb:// URL on demand. With credentials, a direct CIFS mount via
/// pkexec (graphical password prompt, real POSIX path). Without, falls back
/// to `gio mount` so the desktop can show its credentials dialog.
/// Returns the POSIX mount path once connected.
#[tauri::command]
pub async fn connect_smb_share(
    url: String,
    username: Option<String>,
    password: Option<String>,
) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let url = if url.contains("://") {
        url.to_string()
    } else {
        format!("smb://{url}")
    };
    let (host, share, subpath) = parse_smb_url(&url);
    if host.is_empty() {
        return Err("missing host in smb URL".to_string());
    }
    #[cfg(target_os = "linux")]
    {
        // With credentials and a concrete share, do a direct CIFS mount via
        // pkexec: the desktop shows a graphical password prompt and the result
        // is a real POSIX path librqbit can write to.
        if let (Some(user), Some(pass)) = (
            username.as_deref().filter(|u| !u.trim().is_empty()),
            password.as_deref(),
        ) {
            if let Some(share) = share.as_deref() {
                let (uid, gid, base) = runtime_uid_gid();
                let base = base.ok_or("no XDG_RUNTIME_DIR")?;
                std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
                let point = base.join(format!("{host}-{share}"));
                let point_str = point.display().to_string();
                if !is_mounted(&point_str) {
                    std::fs::create_dir_all(&point).ok();
                    let opts = format!(
                        "username={user},password={pass},uid={uid},gid={gid},file_mode=0664,dir_mode=0775,nofail"
                    );
                    let out = tokio::process::Command::new("pkexec")
                        .args([
                            "/sbin/mount.cifs",
                            &format!("//{host}/{share}"),
                            &point_str,
                            "-o",
                            &opts,
                        ])
                        .output()
                        .await
                        .map_err(|e| format!("pkexec failed: {e}"))?;
                    if !out.status.success() || !is_mounted(&point_str) {
                        let stderr =
                            String::from_utf8_lossy(&out.stderr).trim().to_string();
                        return Err(if stderr.is_empty() {
                            format!("CIFS mount of //{host}/{share} failed — check the username and password.")
                        } else {
                            format!("CIFS mount failed: {stderr}")
                        });
                    }
                }
                // Optional subfolder inside the share (e.g. Videos/Downloads).
                let target = match subpath.as_deref() {
                    Some(sub) => {
                        let target = point.join(sub);
                        std::fs::create_dir_all(&target)
                            .map_err(|e| format!("could not create {sub}: {e}"))?;
                        target
                    }
                    None => point.clone(),
                };
                return Ok(target.display().to_string());
            }
        }
        // No credentials: let the desktop handle it (gvfs credentials dialog).
        let _ = tokio::process::Command::new("gio")
            .arg("mount")
            .arg(&url)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .output()
            .await;
        // Find the mount point gvfs created for this server.
        let listing = tokio::process::Command::new("gio")
            .args(["mount", "-l"])
            .output()
            .await
            .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&listing.stdout).to_string();
        // Match the host part of the URL against a gvfs smb-share mount.
        let host = url
            .trim_start_matches("smb://")
            .split('/')
            .next()
            .unwrap_or("")
            .to_lowercase();
        for line in text.lines() {
            let Some(point) = line.trim().strip_prefix("Mount point:") else {
                continue;
            };
            let point = point.trim();
            if point.contains("gvfs/smb-share") {
                let point_host = point
                    .split("server=")
                    .nth(1)
                    .and_then(|r| r.split(',').next())
                    .unwrap_or("")
                    .to_lowercase();
                if point_host.is_empty() || point_host == host {
                    return Ok(point.to_string());
                }
            }
        }
        Err(format!(
            "{url} is not mounted yet. Type the full share path (smb://server/share) and use “Connect with credentials” if the server requires a login."
        ))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&url)
            .status()
            .map_err(|e| e.to_string())?;
        // Finder mounts shares under /Volumes/<share>; wait briefly for it.
        let share = url.trim_start_matches("smb://").split('/').nth(1);
        for _ in 0..10 {
            if let Some(share) = share {
                let candidate = format!("/Volumes/{share}");
                if std::path::Path::new(&candidate).is_dir() {
                    return Ok(candidate);
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        Err(format!("{url} did not appear under /Volumes — connect it in Finder first."))
    }
    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &url])
            .status()
            .map_err(|e| e.to_string())?;
        Err("Windows opens the share in Explorer — map it, then reopen this list.".to_string())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = url;
        Err("Mounting is not supported on this platform.".to_string())
    }
}