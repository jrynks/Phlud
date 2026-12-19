//! Persistence: settings and saved torrents as JSON in the app config dir
//! (`<config>/dev.tortuga/`). Plain files, no account, no license checks.

use std::fs;
use std::path::{Path, PathBuf};

use crate::models::{Settings, Torrent};

pub fn config_dir() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("dev.tortuga"))
}

fn settings_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("settings.json"))
}

fn saved_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("saved.json"))
}

pub fn load_settings() -> Settings {
    let mut settings = settings_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Settings>(&s).ok())
        .unwrap_or_default();
    // Older builds could accumulate duplicates in these lists; clean on load.
    let dedupe = |v: &mut Vec<String>| {
        let mut seen = std::collections::HashSet::new();
        v.retain(|s| seen.insert(s.clone()));
    };
    dedupe(&mut settings.known_sites);
    dedupe(&mut settings.disabled_sites);
    dedupe(&mut settings.hidden_sites);
    settings.known_sites.sort();
    settings
}

pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let dir = config_dir().ok_or("no config directory")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    write_atomic(&dir.join("settings.json"), settings)
}

pub fn load_saved() -> Vec<Torrent> {
    saved_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Vec<Torrent>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_saved(list: &[Torrent]) -> Result<(), String> {
    let dir = config_dir().ok_or("no config directory")?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    write_atomic(&dir.join("saved.json"), list)
}

fn write_atomic<T: serde::Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}