//! System tray icon with live download/upload speed display, status badge,
//! quick transfer controls, and close-to-tray window management.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::downloads::TransferSummary;
use crate::AppState;

const TRAY_ID: &str = "tortuga-tray";

/// Shared handles for updating tray menu labels and coordinating clean exit.
pub struct TrayState {
    pub quitting: AtomicBool,
    window_visible: AtomicBool,
    toggle_item: MenuItem<Wry>,
}

impl TrayState {
    pub fn set_window_visible(&self, visible: bool) {
        if self.window_visible.swap(visible, Ordering::SeqCst) == visible {
            return;
        }
        let label = if visible {
            "Hide Tortuga"
        } else {
            "Show Tortuga"
        };
        let _ = self.toggle_item.set_text(label);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IconBadge {
    Idle,
    Downloading,
    Seeding,
    ActiveBoth,
}

impl IconBadge {
    fn from_summary(s: &TransferSummary) -> Self {
        let down = s.download_bps > 0 || s.downloading_count > 0;
        let up = s.upload_bps > 0 || s.seeding_count > 0;
        match (down, up) {
            (true, true) => Self::ActiveBoth,
            (true, false) => Self::Downloading,
            (false, true) => Self::Seeding,
            (false, false) => Self::Idle,
        }
    }
}

fn format_speed(bps: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let v = bps as f64;
    if bps == 0 {
        "0 B/s".to_string()
    } else if bps < 1024 {
        format!("{bps} B/s")
    } else if v < MB {
        format!("{:.1} KB/s", v / KB)
    } else if v < GB {
        format!("{:.2} MB/s", v / MB)
    } else {
        format!("{:.2} GB/s", v / GB)
    }
}

fn format_speed_compact(bps: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let v = bps as f64;
    if bps < 1024 {
        format!("{bps} B/s")
    } else if v < 100.0 * KB {
        format!("{:.1} KB/s", v / KB)
    } else if v < MB {
        format!("{:.0} KB/s", v / KB)
    } else if v < 10.0 * MB {
        format!("{:.1} MB/s", v / MB)
    } else if v < GB {
        format!("{:.0} MB/s", v / MB)
    } else {
        format!("{:.1} GB/s", v / GB)
    }
}

fn format_status_line(s: &TransferSummary) -> String {
    let mut parts = Vec::new();
    if s.downloading_count > 0 {
        parts.push(format!("{} downloading", s.downloading_count));
    }
    if s.seeding_count > 0 {
        parts.push(format!("{} seeding", s.seeding_count));
    }
    if s.paused_count > 0 && parts.is_empty() {
        parts.push(format!("{} paused", s.paused_count));
    }
    if parts.is_empty() {
        "Idle — Harbor clear".to_string()
    } else {
        parts.join(" · ")
    }
}

fn format_tray_title(s: &TransferSummary) -> String {
    match (s.download_bps > 0, s.upload_bps > 0) {
        (true, true) => format!(
            "↓ {} ↑ {}",
            format_speed_compact(s.download_bps),
            format_speed_compact(s.upload_bps)
        ),
        (true, false) => format!("↓ {}", format_speed_compact(s.download_bps)),
        (false, true) => format!("↑ {}", format_speed_compact(s.upload_bps)),
        (false, false) => {
            if cfg!(target_os = "macos") {
                String::new()
            } else {
                "Tortuga".to_string()
            }
        }
    }
}

/// Draw a crisp filled circle with a dark 1px border onto an RGBA buffer.
fn draw_dot(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: [u8; 4],
) {
    let border = [12u8, 18, 28, 255];
    let outer_r = radius + 1.25;
    let min_x = (cx - outer_r).floor().max(0.0) as u32;
    let max_x = (cx + outer_r).ceil().min((width.saturating_sub(1)) as f32) as u32;
    let min_y = (cy - outer_r).floor().max(0.0) as u32;
    let max_y = (cy + outer_r).ceil().min((height.saturating_sub(1)) as f32) as u32;

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > outer_r {
                continue;
            }
            let color = if dist <= radius { fill } else { border };
            let alpha = if dist > outer_r - 0.8 {
                ((outer_r - dist) / 0.8).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let idx = ((y * width + x) * 4) as usize;
            if idx + 3 >= rgba.len() {
                continue;
            }
            let inv = 1.0 - alpha;
            rgba[idx] = (color[0] as f32 * alpha + rgba[idx] as f32 * inv) as u8;
            rgba[idx + 1] = (color[1] as f32 * alpha + rgba[idx + 1] as f32 * inv) as u8;
            rgba[idx + 2] = (color[2] as f32 * alpha + rgba[idx + 2] as f32 * inv) as u8;
            rgba[idx + 3] = (255.0 * alpha + rgba[idx + 3] as f32 * inv).min(255.0) as u8;
        }
    }
}

/// Produce a badged copy of the base icon RGBA for the given activity state.
fn build_badged_icon(base_rgba: &[u8], width: u32, height: u32, badge: IconBadge) -> Image<'static> {
    let mut rgba = base_rgba.to_vec();
    let w = width as f32;
    let h = height as f32;
    let r = (w.min(h) * 0.19).max(3.0);
    let teal = [45, 212, 191, 255];
    let gold = [240, 180, 41, 255];

    match badge {
        IconBadge::Idle => {}
        IconBadge::Downloading => {
            draw_dot(&mut rgba, width, height, w - r - 1.5, h - r - 1.5, r, teal);
        }
        IconBadge::Seeding => {
            draw_dot(&mut rgba, width, height, w - r - 1.5, h - r - 1.5, r, gold);
        }
        IconBadge::ActiveBoth => {
            let sr = (r * 0.82).max(2.5);
            draw_dot(
                &mut rgba,
                width,
                height,
                w - sr * 3.1 - 1.5,
                h - sr - 1.5,
                sr,
                teal,
            );
            draw_dot(&mut rgba, width, height, w - sr - 1.5, h - sr - 1.5, sr, gold);
        }
    }

    Image::new_owned(rgba, width, height)
}

/// Bring the main window back from the tray and focus it.
pub fn show_main_window(app: &AppHandle<Wry>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    if let Some(tray_state) = app.try_state::<TrayState>() {
        tray_state.set_window_visible(true);
    }
}

/// Hide the main window to the system tray.
pub fn hide_main_window(app: &AppHandle<Wry>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    if let Some(tray_state) = app.try_state::<TrayState>() {
        tray_state.set_window_visible(false);
    }
}

fn toggle_main_window(app: &AppHandle<Wry>) {
    let visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if visible {
        hide_main_window(app);
    } else {
        show_main_window(app);
    }
}

/// Create the system tray icon, menu, event handlers, and live speed updater.
pub fn setup(app: &tauri::App<Wry>) -> tauri::Result<()> {
    let speed_item = MenuItem::with_id(app, "speed", "↓ 0 B/s  ·  ↑ 0 B/s", false, None::<&str>)?;
    let status_item = MenuItem::with_id(app, "status", "Idle — Harbor clear", false, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let toggle_item = MenuItem::with_id(app, "toggle", "Hide Tortuga", true, None::<&str>)?;
    let cargo_item = MenuItem::with_id(app, "cargo", "Open Cargo (Downloads)", true, None::<&str>)?;
    let pause_resume_item =
        MenuItem::with_id(app, "pause_resume", "No Active Transfers", false, None::<&str>)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Tortuga", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &speed_item,
            &status_item,
            &sep1,
            &toggle_item,
            &cargo_item,
            &pause_resume_item,
            &sep2,
            &quit_item,
        ],
    )?;

    let base_icon = app.default_window_icon().map(|img| {
        (
            img.rgba().to_vec(),
            img.width(),
            img.height(),
        )
    });

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Tortuga — Idle\n↓ 0 B/s  ↑ 0 B/s")
        .show_menu_on_left_click(cfg!(target_os = "linux"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle_main_window(app),
            "cargo" => {
                show_main_window(app);
                let _ = app.emit("navigate", "downloads");
            }
            "pause_resume" => {
                let downloads = Arc::clone(&app.state::<AppState>().downloads);
                tauri::async_runtime::spawn(async move {
                    let summary = downloads.transfer_summary().await;
                    if summary.active_managed_count > 0 {
                        downloads.pause_all().await;
                    } else if summary.paused_count > 0 {
                        downloads.resume_all().await;
                    }
                });
            }
            "quit" => {
                if let Some(tray_state) = app.try_state::<TrayState>() {
                    tray_state.quitting.store(true, Ordering::SeqCst);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_window(tray.app_handle());
            }
        });

    if let Some((rgba, w, h)) = &base_icon {
        builder = builder.icon(Image::new_owned(rgba.clone(), *w, *h));
    }

    let tray = builder.build(app)?;

    app.manage(TrayState {
        quitting: AtomicBool::new(false),
        window_visible: AtomicBool::new(true),
        toggle_item,
    });

    // Background task: refresh tray tooltip, title, menu speeds, and activity badge.
    let app_handle = app.handle().clone();
    let downloads = Arc::clone(&app.state::<AppState>().downloads);

    tauri::async_runtime::spawn(async move {
        let mut last_speed_text = String::from("↓ 0 B/s  ·  ↑ 0 B/s");
        let mut last_status_text = String::from("Idle — Harbor clear");
        let mut last_tooltip = String::from("Tortuga — Idle\n↓ 0 B/s  ↑ 0 B/s");
        let mut last_title = String::new();
        let mut last_pause_label = String::from("No Active Transfers");
        let mut last_pause_enabled = false;
        let mut last_badge = IconBadge::Idle;

        let mut interval = tokio::time::interval(Duration::from_millis(1500));
        loop {
            interval.tick().await;

            // Keep Show/Hide menu label synced if the window was shown/hidden externally.
            if let (Some(win), Some(tray_state)) = (
                app_handle.get_webview_window("main"),
                app_handle.try_state::<TrayState>(),
            ) {
                if let Ok(vis) = win.is_visible() {
                    tray_state.set_window_visible(vis);
                }
            }

            let summary = downloads.transfer_summary().await;

            let speed_text = format!(
                "↓ {}  ·  ↑ {}",
                format_speed(summary.download_bps),
                format_speed(summary.upload_bps)
            );
            if speed_text != last_speed_text {
                let _ = speed_item.set_text(&speed_text);
                last_speed_text = speed_text;
            }

            let status_text = format_status_line(&summary);
            if status_text != last_status_text {
                let _ = status_item.set_text(&status_text);
                last_status_text = status_text.clone();
            }

            let tooltip = format!(
                "Tortuga — {}\n↓ {}  ↑ {}",
                status_text,
                format_speed(summary.download_bps),
                format_speed(summary.upload_bps)
            );
            if tooltip != last_tooltip {
                let _ = tray.set_tooltip(Some(&tooltip));
                last_tooltip = tooltip;
            }

            let title = format_tray_title(&summary);
            if title != last_title {
                let _ = tray.set_title(Some(&title));
                last_title = title;
            }

            let (pause_label, pause_enabled) = if summary.active_managed_count > 0 {
                ("Pause All Transfers".to_string(), true)
            } else if summary.paused_count > 0 {
                ("Resume All Transfers".to_string(), true)
            } else {
                ("No Active Transfers".to_string(), false)
            };
            if pause_label != last_pause_label {
                let _ = pause_resume_item.set_text(&pause_label);
                last_pause_label = pause_label;
            }
            if pause_enabled != last_pause_enabled {
                let _ = pause_resume_item.set_enabled(pause_enabled);
                last_pause_enabled = pause_enabled;
            }

            let badge = IconBadge::from_summary(&summary);
            if badge != last_badge {
                if let Some((rgba, w, h)) = &base_icon {
                    let img = build_badged_icon(rgba, *w, *h, badge);
                    let _ = tray.set_icon(Some(img));
                }
                last_badge = badge;
            }
        }
    });

    Ok(())
}
