import type { Settings } from "../types";
import { SORT_NAMES } from "../types";

interface Props {
  settings: Settings;
  onChange: (settings: Settings) => void;
}

export default function SettingsPage({ settings, onChange }: Props) {
  const set = (patch: Partial<Settings>) => onChange({ ...settings, ...patch });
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