# Tortuga

**Tortuga** is a free, open-source, cross-platform torrent search & download app for
Windows, macOS, and Linux. Its wire protocol was recovered by reverse-engineering
the original compiled app with [REA](https://github.com/morluto/rea) (Ghidra) and
rebuilding it from scratch — with **no paywall, no account, and no limits**:
every feature is unlimited for everyone.

Built with [Tauri v2](https://tauri.app) (Rust backend) and React + TypeScript.

## Features

- 🔍 **Multi-site torrent search** with pagination (load more)
- 💡 **Search suggestions** while typing (Google autocomplete, toggleable)
- 🕐 **Recent searches** stored locally (toggleable, max 8)
- 🔥 **Browse cards** — most seeded today / this week / this month, and newest
- 🧹 **Client-side filters** — site, type, verified-only, required words, adult
- ↕️ **Sorting** — most seeders, most leechers, newest, largest, smallest, plus
  clickable column sorting
- 🧲 **Magnet actions** — open with your default client, copy to clipboard,
  resolve missing magnets via the service, open the source page, save/bookmark
- ⭐ **Saved torrents** kept locally, with copy-all-links
- 🌗 **Light / dark theme** (follows the system or manual) and larger text sizes
- 📴 **Offline awareness** — searches retry automatically when you are back online
- ⌨️ Keyboard shortcuts (`/` focuses search, `Esc` dismisses, arrow keys navigate
  suggestions)
- 🆓 **No account, no trial, no daily limits** — the original app's Free/Pro
  tiers, license service, and checkout are intentionally not part of Tortuga

## How it works

The backend speaks the same wire protocol the original app uses (`snowfl.com`):

1. The service token is bootstrapped from the home page's `b.min.js` script and
   cached; it is re-fetched automatically when the service rejects a stale token.
2. Searches hit `https://snowfl.com/{token}/{query}/{session}/{page}/SEED/NONE/{adult}`
   (pages are 0-indexed); browse cards use the top-list endpoint with 24 h / 7 d /
   30 d seed windows.
3. Results are parsed with the original app's exact keep-rules, size/age
   parsers, and dedupe ids (uppercase BTIH from the magnet, else the page URL).
4. Missing magnets are resolved through the base64 page-URL resolver endpoint.

All protocol details were recovered by decompiling the original app (v3.0.0)
with REA/Ghidra.

Settings and saved torrents live as plain JSON in your system config directory
(`dev.tortuga/`). No telemetry, no sign-in.

## Building

Prerequisites: [Rust](https://rustup.rs) (stable), Node.js 20+, and the
[Tauri v2 system dependencies](https://tauri.app/start/prerequisites/) for your
platform.

```sh
npm install

# development (hot reload)
npm run tauri dev

# production bundles (installer per platform)
npm run tauri build
```

Release bundles are written to `src-tauri/target/release/bundle/`
(`.deb` / `.rpm` / `.AppImage` / pacman archive on Linux, `.msi`/`.exe` on
Windows, `.dmg`/`.app` on macOS).

## License

Open source — the project is intended to be free for everyone, forever.
(Add your preferred `LICENSE` file before publishing.)

## Acknowledgements

- Protocol and behavior recovered from the original app's compiled binary using
  [REA — Reverse Engineer Anything](https://github.com/morluto/rea).
- Built with Tauri, React, and TypeScript.