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
#[derive(Clone, Serialize)]
pub struct NetworkFolder {
    pub label: String,
    pub path: String,
}

fn push_unique(
    out: &mut Vec<NetworkFolder>,
    seen: &mut std::collections::HashSet<String>,
    label: String,
    path: String,
) {
    if path.is_empty() || !seen.insert(path.clone()) {
        return;
    }
    out.push(NetworkFolder { label, path });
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
            push_unique(out, seen, format!("//{server}/{share} (SMB)"), path);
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
                push_unique(out, seen, format!("{token} (SMB)"), token.to_string());
            } else if token.ends_with(":\\") && token.len() == 3 {
                // A mapped drive letter; resolve it to its UNC target when possible.
                push_unique(out, seen, format!("{token} (mapped drive)"), token.to_string());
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
        collect_mounts(&mut out, &mut seen);
    }
    #[cfg(target_os = "macos")]
    collect_mounts(&mut out, &mut seen);
    #[cfg(windows)]
    collect_mounts(&mut out, &mut seen);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}