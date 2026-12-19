//! Embedded BitTorrent engine (librqbit): start, monitor, pause, resume,
//! and remove downloads. Sessions persist to the app config directory, so
//! downloads resume across restarts and finished torrents keep seeding.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use librqbit::{
    AddTorrent, AddTorrentOptions, Magnet, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentStatsState,
};
use serde::Serialize;
use tauri::State;
use tokio::sync::Mutex;

use crate::store;
use crate::AppState;

/// Synthetic IDs for magnets still resolving metadata (kept separate from
/// librqbit's sequential 0, 1, 2… IDs and well within JS safe integer range).
const PENDING_ID_BASE: usize = 1_000_000;

/// Aggregate transfer stats for the system tray indicator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransferSummary {
    pub download_bps: u64,
    pub upload_bps: u64,
    pub downloading_count: usize,
    pub seeding_count: usize,
    pub paused_count: usize,
    /// Managed (non-pending) active torrents that can actually be paused.
    pub active_managed_count: usize,
}

impl TransferSummary {
    pub fn has_active(&self) -> bool {
        self.downloading_count > 0 || self.seeding_count > 0
    }
}

/// Serializable snapshot of one managed torrent.
#[derive(Clone, Serialize)]
pub struct DownloadInfo {
    pub id: usize,
    pub info_hash: String,
    pub name: String,
    /// "resolving" | "initializing" | "downloading" | "seeding" | "paused" | "error"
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

struct PendingDownload {
    id: usize,
    info_hash: String,
    name: String,
    output_folder: String,
    error: Option<String>,
    abort: Option<tokio::task::AbortHandle>,
}

fn pending_snapshot(p: &PendingDownload) -> DownloadInfo {
    DownloadInfo {
        id: p.id,
        info_hash: p.info_hash.clone(),
        name: p.name.clone(),
        state: if p.error.is_some() {
            "error".to_string()
        } else {
            "resolving".to_string()
        },
        paused: false,
        finished: false,
        progress: 0.0,
        downloaded_bytes: 0,
        total_bytes: 0,
        uploaded_bytes: 0,
        download_bps: 0,
        upload_bps: 0,
        eta_seconds: None,
        output_folder: p.output_folder.clone(),
        error: p.error.clone(),
    }
}

/// Unescape octal sequences (`\040`, `\011`, `\012`, `\134`) from `/proc/mounts`.
#[cfg(target_os = "linux")]
fn unescape_proc_mount(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let oct = &bytes[i + 1..i + 4];
            if oct.iter().all(|b| (b'0'..=b'7').contains(b)) {
                let val = (oct[0] - b'0') * 64 + (oct[1] - b'0') * 8 + (oct[2] - b'0');
                out.push(val);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Fail fast if the chosen output folder points into an unmounted tortuga share
/// or cannot be created/accessed.
fn validate_output_folder(output_folder: Option<&str>) -> Result<(), String> {
    let Some(folder) = output_folder else {
        return Ok(());
    };
    #[cfg(target_os = "linux")]
    {
        let mut prefix = std::path::PathBuf::new();
        let mut saw_shares = false;
        for comp in std::path::Path::new(folder).components() {
            prefix.push(comp);
            if saw_shares {
                let mount_point = prefix.display().to_string();
                if !is_mounted(&mount_point) {
                    return Err(format!(
                        "Network share is not mounted ({mount_point}) — reconnect it in Settings → Downloads"
                    ));
                }
                break;
            }
            if comp.as_os_str() == "tortuga-shares" {
                saw_shares = true;
            }
        }
    }
    std::fs::create_dir_all(folder)
        .map_err(|e| format!("cannot access download folder {folder}: {e}"))?;
    Ok(())
}

pub struct DownloadManager {
    session: Mutex<Option<Arc<Session>>>,
    pending: std::sync::Mutex<Vec<PendingDownload>>,
    next_pending_id: AtomicUsize,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
            pending: std::sync::Mutex::new(Vec::new()),
            next_pending_id: AtomicUsize::new(PENDING_ID_BASE),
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
            client_name_and_version: Some("tortuga 0.1.0".into()),
            ..Default::default()
        };
        let session = Session::new_with_opts(PathBuf::from(default_dir), opts)
            .await
            .map_err(|e| format!("torrent session: {e}"))?;
        *guard = Some(session.clone());
        Ok(session)
    }

    /// Queue a magnet download without blocking on peer/DHT metadata resolution.
    /// Returns immediately with a "resolving" snapshot (or the existing snapshot
    /// if this torrent is already pending or managed).
    pub async fn start_download(
        self: &Arc<Self>,
        default_dir: String,
        state_dir: PathBuf,
        magnet: String,
        output_folder: Option<String>,
        name: Option<String>,
    ) -> Result<DownloadInfo, String> {
        let output_folder = output_folder
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        validate_output_folder(output_folder.as_deref())?;

        let parsed = Magnet::parse(&magnet).map_err(|e| format!("invalid magnet link: {e}"))?;
        let id20 = parsed
            .as_id20()
            .ok_or_else(|| "magnet link is missing a BitTorrent v1 info hash".to_string())?;
        let info_hash = id20.as_string();
        let display_name = name
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or(parsed.name)
            .unwrap_or_else(|| info_hash.clone());
        let effective_folder = output_folder.clone().unwrap_or_else(|| default_dir.clone());

        // If the session is already live and manages this torrent, return it right away.
        if let Some(session) = self.session.lock().await.clone() {
            if let Some(existing) = session.get(librqbit::api::TorrentIdOrHash::Hash(id20)) {
                return Ok(snapshot(existing.id(), &existing));
            }
        }

        // Deduplicate rapid clicks; replace any prior failed entry so retries work cleanly.
        let (pending_id, info) = {
            let mut pending = self.pending.lock().unwrap();
            if let Some(existing) = pending
                .iter()
                .find(|p| p.info_hash == info_hash && p.error.is_none())
            {
                return Ok(pending_snapshot(existing));
            }
            pending.retain(|p| p.info_hash != info_hash);

            let pending_id = self.next_pending_id.fetch_add(1, Ordering::Relaxed);
            let entry = PendingDownload {
                id: pending_id,
                info_hash: info_hash.clone(),
                name: display_name,
                output_folder: effective_folder,
                error: None,
                abort: None,
            };
            let info = pending_snapshot(&entry);
            pending.push(entry);
            (pending_id, info)
        };

        // Resolve magnet metadata & add to librqbit in the background so the UI
        // responds immediately even when peers/DHT are slow or unreachable.
        let mgr = Arc::clone(self);
        let join = tokio::spawn(async move {
            let mut added_id: Option<usize> = None;
            let result: Result<(), String> = async {
                let session = mgr.ensure_session(&default_dir, &state_dir).await?;
                if session
                    .get(librqbit::api::TorrentIdOrHash::Hash(id20))
                    .is_some()
                {
                    return Ok(());
                }
                let opts = AddTorrentOptions {
                    output_folder,
                    overwrite: true,
                    ..Default::default()
                };
                let resp = session
                    .add_torrent(AddTorrent::from_url(&magnet), Some(opts))
                    .await
                    .map_err(|e| format!("could not add torrent: {e}"))?;
                added_id = resp.into_handle().map(|h| h.id());
                Ok(())
            }
            .await;

            let still_pending = {
                let mut pending = mgr.pending.lock().unwrap();
                match result {
                    Ok(()) => {
                        let existed = pending.iter().any(|p| p.id == pending_id);
                        pending.retain(|p| p.id != pending_id);
                        existed
                    }
                    Err(err) => {
                        if let Some(p) = pending.iter_mut().find(|p| p.id == pending_id) {
                            p.error = Some(err);
                            p.abort = None;
                            true
                        } else {
                            false
                        }
                    }
                }
            };

            // If the user cancelled while add_torrent was in flight, avoid leaving
            // an orphaned download running inside librqbit.
            if !still_pending {
                if let Some(id) = added_id {
                    if let Some(session) = mgr.session.lock().await.clone() {
                        let _ = session
                            .delete(librqbit::api::TorrentIdOrHash::Id(id), false)
                            .await;
                    }
                }
            }
        });

        {
            let mut pending = self.pending.lock().unwrap();
            if let Some(p) = pending.iter_mut().find(|p| p.id == pending_id) {
                p.abort = Some(join.abort_handle());
            } else {
                join.abort();
            }
        }

        Ok(info)
    }

    pub async fn list_downloads(
        &self,
        default_dir: &str,
        state_dir: &PathBuf,
    ) -> Result<Vec<DownloadInfo>, String> {
        let session = self.ensure_session(default_dir, state_dir).await?;
        let (mut out, live_hashes) = session.with_torrents(|torrents| {
            let mut out = Vec::new();
            let mut live_hashes = std::collections::HashSet::new();
            for (id, handle) in torrents {
                let info = snapshot(id, handle);
                live_hashes.insert(info.info_hash.clone());
                out.push(info);
            }
            (out, live_hashes)
        });
        let pending = self.pending.lock().unwrap();
        for p in pending.iter() {
            if !live_hashes.contains(&p.info_hash) {
                out.push(pending_snapshot(p));
            }
        }
        Ok(out)
    }

    pub async fn remove_download(
        &self,
        default_dir: &str,
        state_dir: &PathBuf,
        id: usize,
        delete_files: bool,
    ) -> Result<(), String> {
        let removed_pending = {
            let mut pending = self.pending.lock().unwrap();
            if let Some(pos) = pending.iter().position(|p| p.id == id) {
                Some(pending.remove(pos))
            } else {
                None
            }
        };
        if let Some(p) = removed_pending {
            if let Some(abort) = p.abort {
                abort.abort();
            }
            return Ok(());
        }
        let session = self.ensure_session(default_dir, state_dir).await?;
        session
            .delete(librqbit::api::TorrentIdOrHash::Id(id), delete_files)
            .await
            .map_err(|e| e.to_string())
    }

    /// Lightweight aggregate speed & state summary for the system tray.
    /// Does not create a session if one has not started yet.
    pub async fn transfer_summary(&self) -> TransferSummary {
        let (mut summary, live_hashes) = if let Some(session) = self.session.lock().await.clone() {
            session.with_torrents(|torrents| {
                let mut summary = TransferSummary::default();
                let mut live_hashes = std::collections::HashSet::new();
                for (_, handle) in torrents {
                    live_hashes.insert(handle.info_hash().as_string());
                    let stats = handle.stats();
                    match &stats.state {
                        TorrentStatsState::Live => {
                            summary.active_managed_count += 1;
                            if stats.finished {
                                summary.seeding_count += 1;
                            } else {
                                summary.downloading_count += 1;
                            }
                            if let Some(live) = &stats.live {
                                summary.download_bps = summary
                                    .download_bps
                                    .saturating_add(live.download_speed.as_bytes());
                                summary.upload_bps = summary
                                    .upload_bps
                                    .saturating_add(live.upload_speed.as_bytes());
                            }
                        }
                        TorrentStatsState::Initializing { paused: false } => {
                            summary.active_managed_count += 1;
                            summary.downloading_count += 1;
                        }
                        TorrentStatsState::Paused
                        | TorrentStatsState::Initializing { paused: true } => {
                            summary.paused_count += 1;
                        }
                        TorrentStatsState::Error => {}
                    }
                }
                (summary, live_hashes)
            })
        } else {
            (TransferSummary::default(), std::collections::HashSet::new())
        };

        let pending = self.pending.lock().unwrap();
        for p in pending.iter() {
            if p.error.is_none() && !live_hashes.contains(&p.info_hash) {
                summary.downloading_count += 1;
            }
        }

        summary
    }

    /// Pause every currently running torrent.
    pub async fn pause_all(&self) {
        let Some(session) = self.session.lock().await.clone() else {
            return;
        };
        let handles: Vec<Arc<ManagedTorrent>> = session.with_torrents(|torrents| {
            torrents
                .filter(|(_, h)| {
                    let s = h.stats();
                    matches!(
                        s.state,
                        TorrentStatsState::Live | TorrentStatsState::Initializing { paused: false }
                    )
                })
                .map(|(_, h)| Arc::clone(h))
                .collect()
        });
        for h in handles {
            let _ = session.pause(&h).await;
        }
    }

    /// Resume every currently paused torrent.
    pub async fn resume_all(&self) {
        let Some(session) = self.session.lock().await.clone() else {
            return;
        };
        let handles: Vec<Arc<ManagedTorrent>> = session.with_torrents(|torrents| {
            torrents
                .filter(|(_, h)| {
                    let s = h.stats();
                    matches!(
                        s.state,
                        TorrentStatsState::Paused | TorrentStatsState::Initializing { paused: true }
                    )
                })
                .map(|(_, h)| Arc::clone(h))
                .collect()
        });
        for h in handles {
            let _ = session.unpause(&h).await;
        }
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
        (stats.progress_bytes as f64 / stats.total_bytes as f64).clamp(0.0, 1.0)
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

pub fn effective_download_dir_from(configured: &str) -> String {
    if configured.is_empty() {
        default_download_dir()
    } else {
        configured.to_string()
    }
}

fn effective_download_dir(state: &State<'_, AppState>) -> String {
    let configured = state.settings.lock().unwrap().download_dir.clone();
    effective_download_dir_from(&configured)
}

pub fn state_dir() -> PathBuf {
    store::config_dir()
        .unwrap_or_else(|| std::env::temp_dir())
        .join("librqbit")
}

/// Start downloading a magnet link. Returns immediately with a snapshot
/// ("resolving" while metadata is fetched from peers/DHT in the background).
#[tauri::command]
pub async fn start_download(
    state: State<'_, AppState>,
    magnet: String,
    output_folder: Option<String>,
    name: Option<String>,
) -> Result<DownloadInfo, String> {
    let dir = effective_download_dir(&state);
    state
        .downloads
        .start_download(dir, state_dir(), magnet, output_folder, name)
        .await
}

/// Snapshot of every managed or resolving torrent.
#[tauri::command]
pub async fn list_downloads(state: State<'_, AppState>) -> Result<Vec<DownloadInfo>, String> {
    let dir = effective_download_dir(&state);
    state.downloads.list_downloads(&dir, &state_dir()).await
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

/// Remove a torrent from the session (or cancel a pending magnet); optionally delete its files.
#[tauri::command]
pub async fn remove_download(
    state: State<'_, AppState>,
    id: usize,
    delete_files: bool,
) -> Result<(), String> {
    let dir = effective_download_dir(&state);
    state
        .downloads
        .remove_download(&dir, &state_dir(), id, delete_files)
        .await
}

/// Reveal a path (folder or file) in the system file manager.
#[tauri::command]
pub fn reveal_path(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("empty path".to_string());
    }
    let p = std::path::Path::new(trimmed);
    if !p.exists() {
        return Err(format!("path does not exist: {trimmed}"));
    }
    open::that(p).map(|_| ()).map_err(|e| e.to_string())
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

async fn run_capture_async(program: &str, args: &[&str], timeout_secs: u64) -> Option<String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    let fut = cmd.output();
    let output = tokio::time::timeout(std::time::Duration::from_secs(timeout_secs), fut)
        .await
        .ok()?
        .ok()?;
    if !output.status.success() && output.stdout.is_empty() {
        return None;
    }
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
async fn collect_smb_servers(
    out: &mut Vec<NetworkFolder>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Some(browse) = run_capture_async("avahi-browse", &["-r", "-p", "-t", "_smb._tcp"], 8).await
    else {
        return;
    };
    let mut servers: Vec<String> = Vec::new();
    for line in browse.lines() {
        // =;iface;proto;name;domain;host;addr;port;txt
        let cols: Vec<&str> = line.split(';').collect();
        if cols.len() >= 8 && cols[0] == "=" {
            let host = cols[6];
            if is_safe_smb_host(host) && !servers.iter().any(|s| s == host) {
                servers.push(host.to_string());
            }
        }
    }
    for server in servers {
        let mut listed = false;
        let target = format!("//{server}");
        if let Some(list) = run_capture_async("smbclient", &["-N", "-L", &target], 6).await {
            for line in list.lines() {
                // Share lines: "\tSHARE      Disk        ..." (tab-indented, type in col 2)
                if let Some(rest) = line.strip_prefix('\t') {
                    let cols: Vec<&str> = rest.split_whitespace().collect();
                    if cols.len() >= 2 && cols[1] == "Disk" {
                        let share = cols[0];
                        if share.starts_with('$') || !is_safe_smb_share(share) {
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
        let source = unescape_proc_mount(cols[0]);
        let path = unescape_proc_mount(cols[1]);
        let fstype = cols[2];
        if !NET_TYPES.contains(&fstype) {
            continue;
        }
        if !std::path::Path::new(&path).is_dir() {
            continue;
        }
        push_unique(out, seen, format!("{source} ({fstype})"), path, "mount");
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
pub async fn list_network_folders() -> Vec<NetworkFolder> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    #[cfg(target_os = "linux")]
    {
        collect_gvfs(&mut out, &mut seen);
        collect_kio(&mut out, &mut seen);
        collect_mounts(&mut out, &mut seen);
        collect_smb_servers(&mut out, &mut seen).await;
    }
    #[cfg(target_os = "macos")]
    collect_mounts(&mut out, &mut seen);
    #[cfg(windows)]
    collect_mounts(&mut out, &mut seen);
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn is_safe_smb_host(host: &str) -> bool {
    !host.is_empty()
        && !host.starts_with('-')
        && !host.contains("..")
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']' | '_'))
}

fn is_safe_smb_share(share: &str) -> bool {
    !share.is_empty()
        && !share.starts_with('-')
        && share != "."
        && share != ".."
        && !share
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ',' | '\0' | '\r' | '\n'))
        && !share.chars().any(|c| c.is_control())
}

fn validate_smb_subpath(sub: &str) -> Result<PathBuf, String> {
    if sub.contains('\0') {
        return Err("invalid subfolder path".to_string());
    }
    let mut clean = PathBuf::new();
    for comp in std::path::Path::new(sub).components() {
        match comp {
            std::path::Component::Normal(part) => clean.push(part),
            std::path::Component::CurDir => {}
            _ => return Err(format!("invalid subfolder path: {sub}")),
        }
    }
    Ok(clean)
}

/// Temporary `0600` credentials file for `mount.cifs` so passwords never appear
/// in process arguments (`/proc/<pid>/cmdline`) and commas cannot inject mount options.
#[cfg(target_os = "linux")]
struct CifsCredsFile(PathBuf);

#[cfg(target_os = "linux")]
impl CifsCredsFile {
    fn create(base_dir: &std::path::Path, user: &str, pass: &str) -> Result<Self, String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;

        if user.chars().any(|c| matches!(c, '\r' | '\n' | '\0'))
            || pass.chars().any(|c| matches!(c, '\r' | '\n' | '\0'))
        {
            return Err("username and password cannot contain newlines or null bytes".to_string());
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = base_dir.join(format!(".cifs-creds-{}-{nanos}", std::process::id()));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| format!("could not create temporary credentials file: {e}"))?;
        let content = format!("username={user}\npassword={pass}\n");
        if let Err(e) = file.write_all(content.as_bytes()) {
            let _ = std::fs::remove_file(&path);
            return Err(format!("could not write temporary credentials file: {e}"));
        }
        Ok(Self(path))
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(target_os = "linux")]
impl Drop for CifsCredsFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Parse "smb://host/share/subpath" (or "\\\\host\\share\\subpath") into
/// (host, Option<share>, Option<subpath>).
fn parse_smb_url(url: &str) -> (String, Option<String>, Option<String>) {
    let normalized = url.trim().replace('\\', "/");
    let mut rest = normalized.as_str();
    while let Some(stripped) = rest.strip_prefix("smb://") {
        rest = stripped; // tolerate repeated smb:// prefixes
    }
    let rest = rest.trim_start_matches('/').trim_end_matches('/');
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
            (
                if share.is_empty() { None } else { Some(share) },
                it.next()
                    .map(|p| p.trim_start_matches('/').trim_end_matches('/'))
                    .filter(|p| !p.is_empty())
                    .map(|p| p.to_string()),
            )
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
                    Some(dir.join("tortuga-shares")),
                );
            }
        }
        return ("1000".into(), "1000".into(), Some(dir.join("tortuga-shares")));
    }
    ("1000".into(), "1000".into(), None)
}

/// True when `path` currently appears in /proc/mounts.
#[cfg(target_os = "linux")]
fn is_mounted(path: &str) -> bool {
    std::fs::read_to_string("/proc/mounts")
        .map(|m| {
            m.lines().any(|line| {
                line.split_whitespace()
                    .nth(1)
                    .map(unescape_proc_mount)
                    .as_deref()
                    == Some(path)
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
    } else if url.starts_with("\\\\") {
        format!("smb://{}", url.trim_start_matches('\\').replace('\\', "/"))
    } else {
        format!("smb://{url}")
    };
    let (host, share, subpath) = parse_smb_url(&url);
    if !is_safe_smb_host(&host) {
        return Err("invalid or missing host in smb URL".to_string());
    }
    if let Some(s) = share.as_deref() {
        if !is_safe_smb_share(s) {
            return Err(format!("invalid share name: {s}"));
        }
    }
    let clean_subpath = match subpath.as_deref() {
        Some(sub) => Some(validate_smb_subpath(sub)?),
        None => None,
    };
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
                    let creds = CifsCredsFile::create(&base, user, pass)?;
                    let creds_path = creds.path().display().to_string();
                    if creds_path.contains(',') {
                        return Err("invalid runtime directory path".to_string());
                    }
                    let opts = format!(
                        "credentials={creds_path},uid={uid},gid={gid},file_mode=0664,dir_mode=0775,nofail"
                    );
                    let mut cmd = tokio::process::Command::new("pkexec");
                    cmd.args([
                        "/sbin/mount.cifs",
                        &format!("//{host}/{share}"),
                        &point_str,
                        "-o",
                        &opts,
                    ])
                    .kill_on_drop(true);
                    let out = tokio::time::timeout(
                        std::time::Duration::from_secs(60),
                        cmd.output(),
                    )
                    .await
                    .map_err(|_| "mount timed out".to_string())?
                    .map_err(|e| format!("pkexec failed: {e}"))?;
                    // Drop credentials file right away before inspecting errors.
                    drop(creds);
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
                let target = match clean_subpath.as_ref() {
                    Some(sub) if !sub.as_os_str().is_empty() => {
                        let target = point.join(sub);
                        std::fs::create_dir_all(&target)
                            .map_err(|e| format!("could not create {}: {e}", sub.display()))?;
                        target
                    }
                    _ => point.clone(),
                };
                return Ok(target.display().to_string());
            }
        }
        // No credentials: let the desktop handle it (gvfs credentials dialog).
        let _ = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            tokio::process::Command::new("gio")
                .arg("mount")
                .arg(&url)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true)
                .output(),
        )
        .await;
        // Find the mount point gvfs created for this server.
        let listing = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            tokio::process::Command::new("gio")
                .args(["mount", "-l"])
                .kill_on_drop(true)
                .output(),
        )
        .await
        .map_err(|_| "gio mount listing timed out".to_string())?
        .map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&listing.stdout).to_string();
        // Match the host part of the URL against a gvfs smb-share mount.
        let host_lc = host.to_lowercase();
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
                if point_host.is_empty() || point_host == host_lc {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn temp_dirs(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let tmp = std::env::temp_dir().join(format!(
            "tortuga-test-{tag}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dl_dir = tmp.join("downloads");
        let st_dir = tmp.join("state");
        std::fs::create_dir_all(&dl_dir).unwrap();
        std::fs::create_dir_all(&st_dir).unwrap();
        (tmp, dl_dir, st_dir)
    }

    #[tokio::test]
    async fn start_download_does_not_block_on_unreachable_magnet() {
        let (tmp, dl_dir, st_dir) = temp_dirs("nonblock");
        let mgr = Arc::new(DownloadManager::new());
        let magnet = "magnet:?xt=urn:btih:000000000000000000000000000000000000dead&dn=Unreachable+Test";

        let info = tokio::time::timeout(
            Duration::from_secs(2),
            mgr.start_download(
                dl_dir.display().to_string(),
                st_dir.clone(),
                magnet.to_string(),
                None,
                Some("My Torrent".to_string()),
            ),
        )
        .await
        .expect("start_download must return immediately without waiting for peers")
        .expect("start_download should succeed");

        assert_eq!(info.state, "resolving");
        assert_eq!(info.name, "My Torrent");
        assert_eq!(info.info_hash, "000000000000000000000000000000000000dead");
        assert_eq!(info.output_folder, dl_dir.display().to_string());

        // Appears in list_downloads right away.
        let list = mgr
            .list_downloads(&dl_dir.display().to_string(), &st_dir)
            .await
            .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, info.id);
        assert_eq!(list[0].state, "resolving");

        // Rapid duplicate click deduplicates cleanly and returns the same pending entry.
        let dup = mgr
            .start_download(
                dl_dir.display().to_string(),
                st_dir.clone(),
                magnet.to_string(),
                None,
                Some("My Torrent".to_string()),
            )
            .await
            .unwrap();
        assert_eq!(dup.id, info.id);

        // Removing cancels the pending task and clears it from the list.
        mgr.remove_download(&dl_dir.display().to_string(), &st_dir, info.id, false)
            .await
            .unwrap();
        let after = mgr
            .list_downloads(&dl_dir.display().to_string(), &st_dir)
            .await
            .unwrap();
        assert!(after.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn start_download_rejects_invalid_magnet_immediately() {
        let (tmp, dl_dir, st_dir) = temp_dirs("invalid");
        let mgr = Arc::new(DownloadManager::new());

        let err = mgr
            .start_download(
                dl_dir.display().to_string(),
                st_dir,
                "not-a-magnet".to_string(),
                None,
                None,
            )
            .await
            .err()
            .expect("invalid magnet must fail");
        assert!(err.contains("invalid magnet"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn start_download_rejects_unmounted_tortuga_share() {
        let (tmp, dl_dir, st_dir) = temp_dirs("unmounted");
        let mgr = Arc::new(DownloadManager::new());
        let magnet = "magnet:?xt=urn:btih:000000000000000000000000000000000000beef";
        let err = mgr
            .start_download(
                dl_dir.display().to_string(),
                st_dir,
                magnet.to_string(),
                Some("/run/user/1000/tortuga-shares/nonexistent-share/Videos".to_string()),
                None,
            )
            .await
            .err()
            .expect("unmounted share must fail fast");
        assert!(err.contains("not mounted"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_smb_url_handles_smb_and_unc_paths() {
        assert_eq!(
            parse_smb_url("smb://smb://nas.local/Media/Movies/"),
            (
                "nas.local".to_string(),
                Some("Media".to_string()),
                Some("Movies".to_string())
            )
        );
        assert_eq!(
            parse_smb_url(r"\\192.168.1.5\Downloads\Linux"),
            (
                "192.168.1.5".to_string(),
                Some("Downloads".to_string()),
                Some("Linux".to_string())
            )
        );
        assert_eq!(parse_smb_url("smb://nas.local"), ("nas.local".to_string(), None, None));
    }

    #[test]
    fn smb_validation_blocks_injection_and_traversal() {
        assert!(!is_safe_smb_host("-evil"));
        assert!(!is_safe_smb_host("nas,ro"));
        assert!(!is_safe_smb_host("nas/../x"));
        assert!(is_safe_smb_host("192.168.1.10"));
        assert!(is_safe_smb_host("nas.local"));

        assert!(!is_safe_smb_share("media,exec"));
        assert!(!is_safe_smb_share(".."));
        assert!(!is_safe_smb_share("-share"));
        assert!(is_safe_smb_share("Media"));

        assert!(validate_smb_subpath("Movies/2026").is_ok());
        assert!(validate_smb_subpath("../escape").is_err());
        assert!(validate_smb_subpath("/etc/passwd").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unescape_proc_mount_decodes_octal_escapes() {
        assert_eq!(unescape_proc_mount(r"/mnt/My\040NAS\134Dir"), r"/mnt/My NAS\Dir");
        assert_eq!(unescape_proc_mount("/mnt/plain"), "/mnt/plain");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cifs_creds_file_rejects_newlines_and_cleans_up() {
        let (tmp, _, _) = temp_dirs("creds");
        assert!(CifsCredsFile::create(&tmp, "alice\nexec", "pw").is_err());
        assert!(CifsCredsFile::create(&tmp, "alice", "p\rw").is_err());

        let path = {
            let f = CifsCredsFile::create(&tmp, "alice", "pa,ss=1").unwrap();
            let p = f.path().to_path_buf();
            let contents = std::fs::read_to_string(&p).unwrap();
            assert_eq!(contents, "username=alice\npassword=pa,ss=1\n");
            p
        };
        assert!(!path.exists(), "credentials file must be deleted on drop");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}