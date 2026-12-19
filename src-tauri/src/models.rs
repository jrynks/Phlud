//! Data model shared between the backend and the frontend.

use serde::{Deserialize, Serialize};

/// A torrent result. Field names match the frontend contract.
///
/// `size` is bytes (-1 when unknown), `age` is minutes (-1 when unknown),
/// `seeders`/`leechers` are counts (-1 when unknown). `id` is the dedupe key
/// (uppercase BTIH from the magnet, else the page URL).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Torrent {
    pub name: String,
    pub size: i64,
    pub seeders: i32,
    pub leechers: i32,
    pub age: i64,
    pub site: String,
    pub kind: String,
    pub page: String,
    pub magnet: String,
    pub verified: bool,
    pub adult: bool,
    #[serde(default)]
    pub id: String,
}

/// A named download destination. Downloads made with this tag land in `folder`
/// (empty = the default download directory).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DownloadTag {
    pub name: String,
    pub folder: String,
}

/// User settings, persisted as JSON in the app config directory.
///
/// Note: the original app's paywall/account/license/trial keys are intentionally
/// absent — Tortuga is fully open, unlimited, and account-free.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Cached service token (rotated automatically when stale).
    pub token: String,
    /// "system" | "light" | "dark"
    pub theme: String,
    /// 0 = normal, 1 = large, 2 = extra large
    pub text_size: u8,
    /// Show adult results by default.
    pub adult_results: bool,
    /// Keep the last few searches locally.
    pub remember_searches: bool,
    /// Google search suggestions while typing.
    pub suggestions: bool,
    /// Default sort order index (see frontend SortOrder).
    pub sort: u8,
    /// Recent search queries, most recent first (max 8).
    pub recent: Vec<String>,
    /// Torrent sites discovered so far (populated as results arrive).
    pub known_sites: Vec<String>,
    /// Sites the user has switched off in Settings → Sources.
    pub disabled_sites: Vec<String>,
    /// Sites the user removed for good; never rediscovered.
    pub hidden_sites: Vec<String>,
    /// Where downloads are saved. Empty = system Downloads folder.
    pub download_dir: String,
    /// Named download destinations; picking a tag files the download under it.
    pub download_tags: Vec<DownloadTag>,
    /// Keep Tortuga running in the system tray when the window is closed.
    pub minimize_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            token: String::new(),
            theme: "system".to_string(),
            text_size: 0,
            adult_results: false,
            remember_searches: true,
            suggestions: true,
            sort: 0,
            recent: Vec::new(),
            known_sites: Vec::new(),
            disabled_sites: Vec::new(),
            hidden_sites: Vec::new(),
            download_dir: String::new(),
            download_tags: Vec::new(),
            minimize_to_tray: true,
        }
    }
}