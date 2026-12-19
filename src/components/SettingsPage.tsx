import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type { Settings } from "../types";
import { SORT_NAMES } from "../types";
import NetworkFolderModal from "./NetworkFolderModal";
import { CloseIcon, FolderIcon, GlobeIcon, PlusIcon } from "./Icons";

interface Props {
  settings: Settings;
  onChange: (settings: Settings) => void;
  emblemSrc: string;
}

const THEME_OPTIONS: { value: Settings["theme"]; label: string }[] = [
  { value: "system", label: "System" },
  { value: "light", label: "Vellum (Light)" },
  { value: "dark", label: "Harbor (Dark)" },
];

const TEXT_SIZE_OPTIONS = [
  { value: 0, label: "Normal" },
  { value: 1, label: "Large" },
  { value: 2, label: "Extra large" },
];

export default function SettingsPage({ settings, onChange, emblemSrc }: Props) {
  const set = (patch: Partial<Settings>) => onChange({ ...settings, ...patch });
  // Which folder field is picking from the network list: "default" or a tag index.
  const [netTarget, setNetTarget] = useState<"default" | number | null>(null);

  return (
    <div className="settings-page">
      <div className="view-header">
        <div>
          <h2 className="view-title">Ship’s Helm</h2>
          <p className="view-subtitle">
            Customize appearance, search ports, and cargo destinations.
          </p>
        </div>
      </div>

      <div className="settings-grid">
        <section className="settings-card">
          <h3>Appearance</h3>

          <div className="setting-group">
            <span className="setting-label">Theme</span>
            <div className="segmented-control">
              {THEME_OPTIONS.map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  className={settings.theme === opt.value ? "seg-btn active" : "seg-btn"}
                  onClick={() => set({ theme: opt.value })}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-group">
            <span className="setting-label">Text size</span>
            <div className="segmented-control">
              {TEXT_SIZE_OPTIONS.map((opt) => (
                <button
                  key={opt.value}
                  type="button"
                  className={settings.text_size === opt.value ? "seg-btn active" : "seg-btn"}
                  onClick={() => set({ text_size: opt.value })}
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <label className="switch-row">
            <div>
              <span className="switch-title">Minimize to system tray</span>
              <span className="switch-desc">
                Keep transfers running in the tray when closing the window
              </span>
            </div>
            <input
              type="checkbox"
              className="toggle-switch"
              checked={settings.minimize_to_tray}
              onChange={(e) => set({ minimize_to_tray: e.target.checked })}
            />
          </label>
        </section>

        <section className="settings-card">
          <h3>Search</h3>

          <label className="switch-row">
            <div>
              <span className="switch-title">Search suggestions</span>
              <span className="switch-desc">Show autocomplete queries while typing</span>
            </div>
            <input
              type="checkbox"
              className="toggle-switch"
              checked={settings.suggestions}
              onChange={(e) => set({ suggestions: e.target.checked })}
            />
          </label>

          <label className="switch-row">
            <div>
              <span className="switch-title">Remember recent searches</span>
              <span className="switch-desc">Keep your last 8 searches locally</span>
            </div>
            <input
              type="checkbox"
              className="toggle-switch"
              checked={settings.remember_searches}
              onChange={(e) => set({ remember_searches: e.target.checked })}
            />
          </label>

          <label className="switch-row">
            <div>
              <span className="switch-title">Include adult results</span>
              <span className="switch-desc">Return 18+ results by default</span>
            </div>
            <input
              type="checkbox"
              className="toggle-switch"
              checked={settings.adult_results}
              onChange={(e) => set({ adult_results: e.target.checked })}
            />
          </label>

          <label className="field-label setting-sort">
            <span>Default sort order</span>
            <select value={settings.sort} onChange={(e) => set({ sort: Number(e.target.value) })}>
              {SORT_NAMES.map((name, i) => (
                <option key={name} value={i}>
                  {name}
                </option>
              ))}
            </select>
          </label>
        </section>

        <section className="settings-card span-full">
          <h3>Ports &amp; Sources</h3>
          <p className="section-note">
            Torrent sites Tortuga has discovered. Switch any port off to hide its results everywhere.
          </p>
          {settings.known_sites.length === 0 ? (
            <p className="section-note muted-empty">
              Run your first search from the Harbor — discovered ports will appear here automatically.
            </p>
          ) : (
            <div className="source-chips">
              {settings.known_sites.map((site) => {
                const enabled = !settings.disabled_sites.includes(site);
                return (
                  <span className="source-item" key={site}>
                    <button
                      type="button"
                      className={`source-chip ${enabled ? "on" : "off"}`}
                      title={
                        enabled
                          ? "Click to hide results from this port"
                          : "Click to show results again"
                      }
                      onClick={() =>
                        set({
                          disabled_sites: enabled
                            ? [...settings.disabled_sites, site]
                            : settings.disabled_sites.filter((s) => s !== site),
                        })
                      }
                    >
                      <span className="source-dot" aria-hidden="true" />
                      {site}
                    </button>
                    <button
                      type="button"
                      className="icon-btn source-remove"
                      title="Remove this source permanently"
                      onClick={() =>
                        set({
                          known_sites: settings.known_sites.filter((s) => s !== site),
                          hidden_sites: [...settings.hidden_sites, site],
                          disabled_sites: settings.disabled_sites.filter((s) => s !== site),
                        })
                      }
                    >
                      <CloseIcon size={12} />
                    </button>
                  </span>
                );
              })}
            </div>
          )}
        </section>

        <section className="settings-card span-full">
          <h3>Cargo Destinations</h3>
          <p className="section-note">
            Where downloaded torrents are saved. Leave empty to use your system Downloads folder.
          </p>
          <label className="field-label">
            <span>Default download folder</span>
            <div className="folder-row">
              <input
                type="text"
                value={settings.download_dir}
                placeholder="System Downloads folder"
                onChange={(e) => set({ download_dir: e.target.value })}
              />
              <button
                type="button"
                className="btn"
                onClick={async () => {
                  const dir = await open({ directory: true, title: "Choose download folder" });
                  if (typeof dir === "string") set({ download_dir: dir });
                }}
              >
                <FolderIcon size={14} /> Choose…
              </button>
              <button
                type="button"
                className="btn"
                title="Pick a network folder"
                onClick={() => setNetTarget("default")}
              >
                <GlobeIcon size={14} /> Network
              </button>
            </div>
          </label>

          <h3 className="subsection-title">Download Tags</h3>
          <p className="section-note">
            Tags are named destinations. When starting a download, pick a tag and the cargo lands straight in its folder.
          </p>
          <div className="tag-rows">
            {settings.download_tags.map((tag, i) => (
              <div className="tag-row" key={i}>
                <input
                  type="text"
                  value={tag.name}
                  placeholder="Tag name"
                  onChange={(e) =>
                    set({
                      download_tags: settings.download_tags.map((t, j) =>
                        j === i ? { ...t, name: e.target.value } : t,
                      ),
                    })
                  }
                />
                <input
                  type="text"
                  value={tag.folder}
                  placeholder="Empty = default folder"
                  onChange={(e) =>
                    set({
                      download_tags: settings.download_tags.map((t, j) =>
                        j === i ? { ...t, folder: e.target.value } : t,
                      ),
                    })
                  }
                />
                <button
                  type="button"
                  className="btn"
                  onClick={async () => {
                    const dir = await open({
                      directory: true,
                      title: `Choose folder for “${tag.name || "tag"}”`,
                    });
                    if (typeof dir === "string") {
                      set({
                        download_tags: settings.download_tags.map((t, j) =>
                          j === i ? { ...t, folder: dir } : t,
                        ),
                      });
                    }
                  }}
                >
                  <FolderIcon size={14} /> Choose…
                </button>
                <button
                  type="button"
                  className="btn icon-only"
                  title="Pick a network folder"
                  onClick={() => setNetTarget(i)}
                >
                  <GlobeIcon size={14} />
                </button>
                <button
                  type="button"
                  className="btn danger icon-only"
                  title="Remove tag"
                  onClick={() =>
                    set({
                      download_tags: settings.download_tags.filter((_, j) => j !== i),
                    })
                  }
                >
                  <CloseIcon size={14} />
                </button>
              </div>
            ))}
          </div>
          <button
            type="button"
            className="btn"
            onClick={() =>
              set({ download_tags: [...settings.download_tags, { name: "", folder: "" }] })
            }
          >
            <PlusIcon size={14} /> Add tag
          </button>

          {netTarget !== null && (
            <NetworkFolderModal
              title={
                netTarget === "default"
                  ? "Default download folder"
                  : `Folder for “${settings.download_tags[netTarget]?.name || "tag"}”`
              }
              onPick={(path) => {
                if (netTarget === "default") {
                  set({ download_dir: path });
                } else {
                  set({
                    download_tags: settings.download_tags.map((t, j) =>
                      j === netTarget ? { ...t, folder: path } : t,
                    ),
                  });
                }
                setNetTarget(null);
              }}
              onClose={() => setNetTarget(null)}
            />
          )}
        </section>

        <section className="settings-card span-full about-card">
          <img src={emblemSrc} alt="Tortuga" className="about-emblem" />
          <div className="about-body">
            <div className="about-head">
              <h4>TORTUGA</h4>
              <span className="version-pill">v0.1.0</span>
            </div>
            <p>
              Tortuga is free and open source — every feature is unlimited, with no account,
              no telemetry, and no paywalls. Search powered by the snowfl.com index, paired with
              a built-in native BitTorrent engine.
            </p>
          </div>
        </section>
      </div>
    </div>
  );
}
