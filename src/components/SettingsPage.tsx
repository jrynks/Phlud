import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import type { Settings } from "../types";
import { SORT_NAMES } from "../types";
import NetworkFolderModal from "./NetworkFolderModal";

interface Props {
  settings: Settings;
  onChange: (settings: Settings) => void;
}

export default function SettingsPage({ settings, onChange }: Props) {
  const set = (patch: Partial<Settings>) => onChange({ ...settings, ...patch });
  // Which folder field is picking from the network list: "default" or a tag index.
  const [netTarget, setNetTarget] = useState<"default" | number | null>(null);
  return (
    <div className="settings-page">
      <h2>Settings</h2>

      <section>
        <h3>Appearance</h3>
        <label>
          Theme
          <select
            value={settings.theme}
            onChange={(e) => set({ theme: e.target.value as Settings["theme"] })}
          >
            <option value="system">Follow system</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </select>
        </label>
        <label>
          Text size
          <select
            value={settings.text_size}
            onChange={(e) => set({ text_size: Number(e.target.value) })}
          >
            <option value={0}>Normal</option>
            <option value={1}>Large</option>
            <option value={2}>Extra large</option>
          </select>
        </label>
      </section>

      <section>
        <h3>Search</h3>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={settings.suggestions}
            onChange={(e) => set({ suggestions: e.target.checked })}
          />
          Show search suggestions
        </label>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={settings.remember_searches}
            onChange={(e) => set({ remember_searches: e.target.checked })}
          />
          Remember recent searches
        </label>
        <label className="checkbox-label">
          <input
            type="checkbox"
            checked={settings.adult_results}
            onChange={(e) => set({ adult_results: e.target.checked })}
          />
          Include adult results by default
        </label>
        <label>
          Default sort
          <select value={settings.sort} onChange={(e) => set({ sort: Number(e.target.value) })}>
            {SORT_NAMES.map((name, i) => (
              <option key={name} value={i}>
                {name}
              </option>
            ))}
          </select>
        </label>
      </section>

      <section>
        <h3>Sources</h3>
        <p className="section-note">
          Torrent sites Phlud has discovered. Switch one off to hide its results
          everywhere.
        </p>
        {settings.known_sites.length === 0 ? (
          <p className="section-note">
            Search for something first — discovered sites will appear here.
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
                    title={enabled ? "Click to hide results from this site" : "Click to show results again"}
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
                    title="Remove this source for good"
                    onClick={() =>
                      set({
                        known_sites: settings.known_sites.filter((s) => s !== site),
                        hidden_sites: [...settings.hidden_sites, site],
                        disabled_sites: settings.disabled_sites.filter((s) => s !== site),
                      })
                    }
                  >
                    ✕
                  </button>
                </span>
              );
            })}
          </div>
        )}
      </section>

      <section>
        <h3>Downloads</h3>
        <p className="section-note">
          Where downloaded torrents are saved. Leave empty to use your system
          Downloads folder.
        </p>
        <label>
          Save downloads to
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
              Choose…
            </button>
            <button
              type="button"
              className="btn"
              title="Pick a network folder"
              onClick={() => setNetTarget("default")}
            >
              🌐 Network
            </button>
          </div>
        </label>

        <h3 className="subsection-title">Download tags</h3>
        <p className="section-note">
          Tags are named destinations. When you download a torrent, pick a tag
          and the files land in that tag's folder.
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
                Choose…
              </button>
              <button
                type="button"
                className="btn"
                title="Pick a network folder"
                onClick={() => setNetTarget(i)}
              >
                🌐
              </button>
              <button
                type="button"
                className="btn danger"
                onClick={() =>
                  set({
                    download_tags: settings.download_tags.filter((_, j) => j !== i),
                  })
                }
              >
                ✕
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
          ＋ Add tag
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

      <section>
        <h3>About</h3>
        <p>
          Phlud is free and open source — every feature is unlimited, no account
          required. Torrent search powered by the snowfl.com service, the same
          protocol used by the original app.
        </p>
      </section>
    </div>
  );
}