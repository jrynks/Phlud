// Tortuga — an open, unlimited, account-free torrent search & download app.
//
// Backend reverse-engineered from the original Qt/C++ app with REA (Ghidra):
// wire protocol, token bootstrap, result parsing, suggestions, and the
// magnet resolver. No paywall, no account, no trial, no daily limits.

pub mod client;
pub mod downloads;
pub mod models;
pub mod protocol;
pub mod store;
pub mod tray;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use tauri::{Manager, State, WindowEvent};

use client::HttpClient;
use models::{Settings, Torrent};

/// Shared application state.
pub struct AppState {
    pub http: HttpClient,
    pub settings: Mutex<Settings>,
    pub saved: Mutex<Vec<Torrent>>,
    pub downloads: Arc<downloads::DownloadManager>,
}

/// Result of one search/browse request.
#[derive(serde::Serialize)]
pub struct SearchReply {
    pub torrents: Vec<Torrent>,
    /// True when the server returned results and more pages may exist.
    pub has_more: bool,
}

/// Callback invoked whenever the service token changes; persists it.
fn on_token_fn<'a>(state: &'a AppState) -> impl Fn(&str) + 'a {
    move |token: &str| {
        let mut settings = state.settings.lock().unwrap();
        if settings.token != token {
            settings.token = token.to_string();
            let _ = store::save_settings(&settings);
        }
    }
}

fn adult_flag(state: &AppState, adult: Option<bool>) -> bool {
    adult.unwrap_or_else(|| state.settings.lock().unwrap().adult_results)
}

#[tauri::command]
fn new_session() -> String {
    protocol::new_session()
}

#[tauri::command]
async fn search(
    app: State<'_, AppState>,
    query: String,
    session: String,
    page: u32,
    adult: Option<bool>,
) -> Result<SearchReply, String> {
    let query = protocol::clean_query(&query);
    if query.is_empty() {
        return Err("empty query".into());
    }
    let notify = on_token_fn(app.inner());
    let adult = adult_flag(app.inner(), adult);
    let body = app
        .http
        .service_get(
            move |token| protocol::search_url(token, &query, &session, page, adult),
            &notify,
        )
        .await?;
    let torrents = protocol::parse_results(&body)?;
    let has_more = !torrents.is_empty();
    Ok(SearchReply { torrents, has_more })
}

#[tauri::command]
async fn browse(
    app: State<'_, AppState>,
    top_list: u8,
    session: String,
    page: u32,
    adult: Option<bool>,
) -> Result<SearchReply, String> {
    let notify = on_token_fn(app.inner());
    let adult = adult_flag(app.inner(), adult);
    // The top-list endpoint only serves page 0 (the original app hardcodes 0; the
    // server answers HTTP 400 for any other page).
    let _ = page;
    let body = app
        .http
        .service_get(
            move |token| protocol::top_url(token, top_list, &session, 0, adult),
            &notify,
        )
        .await?;
    let torrents = protocol::parse_results(&body)?;
    Ok(SearchReply {
        torrents,
        has_more: false,
    })
}

/// Google autocomplete suggestions (same endpoint the original app uses).
#[tauri::command]
async fn suggestions(
    app: State<'_, AppState>,
    query: String,
    hl: Option<String>,
) -> Result<Vec<String>, String> {
    let hl = hl.unwrap_or_else(|| "en".to_string());
    let hl = percent_encoding::utf8_percent_encode(&hl, percent_encoding::NON_ALPHANUMERIC);
    let q = percent_encoding::utf8_percent_encode(&query, percent_encoding::NON_ALPHANUMERIC);
    let url = format!(
        "https://suggestqueries.google.com/complete/search?client=firefox&ds=yt&hl={hl}&q={q}"
    );
    let body = app.http.plain_get(&url).await?;
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("bad suggestions response: {e}"))?;
    let arr = value
        .get(1)
        .and_then(|v| v.as_array())
        .ok_or("malformed suggestions payload")?;
    Ok(arr
        .iter()
        .filter_map(|v| v.as_str())
        .map(protocol::simplified)
        .filter(|s| !s.is_empty())
        .take(6)
        .collect())
}

/// Resolve a torrent page URL to its magnet link via the service.
#[tauri::command]
async fn fetch_magnet(
    app: State<'_, AppState>,
    page: String,
    site: String,
) -> Result<String, String> {
    if site.is_empty() {
        return Err("missing site".into());
    }
    let notify = on_token_fn(app.inner());
    let body = app
        .http
        .service_get(
            move |token| protocol::magnet_url(token, &page, &site),
            &notify,
        )
        .await?;
    protocol::extract_magnet(&body).ok_or_else(|| "no magnet link in response".to_string())
}

/// Validate that a URL uses an allowed external scheme before opening it.
fn is_allowed_external_url(url: &str) -> bool {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("magnet:?")
}

/// Open a URL (magnet or http/https) with the OS default handler.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !is_allowed_external_url(trimmed) {
        return Err("unsupported URL scheme".to_string());
    }
    open::that(trimmed).map(|_| ()).map_err(|e| e.to_string())
}

/// Copy text to the system clipboard.
#[tauri::command]
fn copy_text(text: String) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard
        .set_text(text)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(app: State<'_, AppState>) -> Settings {
    app.settings.lock().unwrap().clone()
}

#[tauri::command]
fn set_settings(app: State<'_, AppState>, mut settings: Settings) -> Result<(), String> {
    // Preserve the backend-managed service token so stale frontend snapshots
    // never overwrite a freshly rotated token.
    let to_save = {
        let mut current = app.settings.lock().unwrap();
        settings.token = current.token.clone();
        *current = settings;
        current.clone()
    };
    store::save_settings(&to_save)
}

#[tauri::command]
fn list_saved(app: State<'_, AppState>) -> Vec<Torrent> {
    app.saved.lock().unwrap().clone()
}

#[tauri::command]
fn add_saved(app: State<'_, AppState>, torrent: Torrent) -> Result<Vec<Torrent>, String> {
    let mut list = app.saved.lock().unwrap();
    if let Some(pos) = list.iter().position(|t| t.id == torrent.id && !torrent.id.is_empty()) {
        list[pos] = torrent;
    } else {
        list.insert(0, torrent);
    }
    store::save_saved(&list)?;
    Ok(list.clone())
}

#[tauri::command]
fn remove_saved(app: State<'_, AppState>, id: String) -> Result<Vec<Torrent>, String> {
    let mut list = app.saved.lock().unwrap();
    list.retain(|t| t.id != id);
    store::save_saved(&list)?;
    Ok(list.clone())
}

/// Record a recent search (keeps at most 8, most recent first).
#[tauri::command]
fn add_recent(app: State<'_, AppState>, query: String) -> Result<Vec<String>, String> {
    let query = protocol::simplified(&query);
    if query.is_empty() {
        return Ok(app.settings.lock().unwrap().recent.clone());
    }
    let mut settings = app.settings.lock().unwrap();
    if settings.remember_searches {
        settings.recent.retain(|q| q != &query);
        settings.recent.insert(0, query);
        settings.recent.truncate(8);
        store::save_settings(&settings)?;
    }
    Ok(settings.recent.clone())
}

#[tauri::command]
fn clear_recent(app: State<'_, AppState>) -> Result<Vec<String>, String> {
    let mut settings = app.settings.lock().unwrap();
    settings.recent.clear();
    store::save_settings(&settings)?;
    Ok(settings.recent.clone())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let settings = store::load_settings();
    let saved = store::load_saved();
    let http = HttpClient::new();
    http.set_token(&settings.token);

    let downloads_mgr = Arc::new(downloads::DownloadManager::new());
    let warmup_mgr = Arc::clone(&downloads_mgr);
    let warmup_dir = downloads::effective_download_dir_from(&settings.download_dir);

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            http,
            settings: Mutex::new(settings),
            saved: Mutex::new(saved),
            downloads: downloads_mgr,
        })
        .setup(move |app| {
            tray::setup(app)?;
            // Warm up librqbit (DHT + persisted downloads) in the background so
            // magnet resolution is ready as soon as the user clicks download.
            tauri::async_runtime::spawn(async move {
                let _ = warmup_mgr
                    .ensure_session(&warmup_dir, &downloads::state_dir())
                    .await;
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.label() != "main" {
                    return;
                }
                let app = window.app_handle();
                let quitting = app
                    .try_state::<tray::TrayState>()
                    .map(|t| t.quitting.load(Ordering::SeqCst))
                    .unwrap_or(false);
                let minimize_to_tray = app
                    .state::<AppState>()
                    .settings
                    .lock()
                    .unwrap()
                    .minimize_to_tray;
                if !quitting && minimize_to_tray {
                    api.prevent_close();
                    tray::hide_main_window(app);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            new_session,
            search,
            browse,
            suggestions,
            fetch_magnet,
            open_url,
            copy_text,
            get_settings,
            set_settings,
            list_saved,
            add_saved,
            remove_saved,
            add_recent,
            clear_recent,
            downloads::start_download,
            downloads::list_downloads,
            downloads::pause_download,
            downloads::resume_download,
            downloads::remove_download,
            downloads::reveal_path,
            downloads::list_network_folders,
            downloads::connect_smb_share,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app_handle, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = _event
            {
                tray::show_main_window(_app_handle);
            }
        });
}