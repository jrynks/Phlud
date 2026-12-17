import { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import type { DownloadInfo } from "../types";
import { formatBytes } from "../format";

interface Props {
  onToast: (message: string) => void;
}

function formatEta(seconds: number | null): string {
  if (seconds === null || seconds === undefined) return "—";
  if (seconds < 60) return `${seconds}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  return `${h}h ${m}m`;
}

const STATE_LABEL: Record<DownloadInfo["state"], string> = {
  initializing: "Initializing",
  downloading: "Downloading",
  seeding: "Seeding",
  paused: "Paused",
  error: "Error",
};

export default function DownloadsView({ onToast }: Props) {
  const [downloads, setDownloads] = useState<DownloadInfo[]>([]);
  const [loaded, setLoaded] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setDownloads(await api.listDownloads());
      setLoaded(true);
    } catch {
      setLoaded(true);
    }
  }, []);

  useEffect(() => {
    refresh();
    const timer = window.setInterval(refresh, 2000);
    return () => window.clearInterval(timer);
  }, [refresh]);

  const act = async (fn: () => Promise<void>, message: string) => {
    try {
      await fn();
      await refresh();
      onToast(message);
    } catch (e) {
      onToast(String(e));
    }
  };

  const onRemove = async (d: DownloadInfo, deleteFiles: boolean) => {
    const label = deleteFiles
      ? `Remove “${d.name}” and delete its files?`
      : `Remove “${d.name}” from downloads? Files stay on disk.`;
    if (!window.confirm(label)) return;
    await act(
      () => api.removeDownload(d.id, deleteFiles),
      deleteFiles ? "Removed and files deleted" : "Removed",
    );
  };

  return (
    <div className="downloads-view">
      <h2>Downloads</h2>
      {loaded && downloads.length === 0 && (
        <div className="hint">
          Nothing downloading yet. Use the ⬇ button on any search result to start a
          download — finished torrents keep seeding.
        </div>
      )}
      <div className="dl-list">
        {downloads.map((d) => (
          <div key={d.id} className="dl-card">
            <div className="dl-card-head">
              <span className="dl-name" title={d.name}>
                {d.name}
              </span>
              <span className={`dl-state state-${d.state}`}>{STATE_LABEL[d.state]}</span>
            </div>
            <div className="dl-progress" role="progressbar" aria-valuenow={Math.round(d.progress * 100)}>
              <div
                style={{
                  width: `${Math.min(100, Math.max(0, d.progress * 100)).toFixed(1)}%`,
                }}
              />
            </div>
            <div className="dl-meta">
              <span>
                {formatBytes(d.downloaded_bytes)} / {formatBytes(d.total_bytes)} (
                {(d.progress * 100).toFixed(1)}%)
              </span>
              <span>⬇ {formatBytes(d.download_bps)}/s</span>
              <span>⬆ {formatBytes(d.upload_bps)}/s</span>
              <span>ETA {d.finished ? "—" : formatEta(d.eta_seconds)}</span>
            </div>
            {d.error && <div className="dl-error">{d.error}</div>}
            <div className="dl-actions">
              {d.paused ? (
                <button
                  className="btn"
                  onClick={() => act(() => api.resumeDownload(d.id), "Resumed")}
                >
                  Resume
                </button>
              ) : (
                <button
                  className="btn"
                  onClick={() => act(() => api.pauseDownload(d.id), "Paused")}
                >
                  Pause
                </button>
              )}
              {d.output_folder && (
                <button
                  className="btn"
                  onClick={() =>
                    api.revealPath(d.output_folder).catch((e) => onToast(String(e)))
                  }
                >
                  Open folder
                </button>
              )}
              <button className="btn danger" onClick={() => onRemove(d, false)}>
                Remove
              </button>
              <button className="btn danger" onClick={() => onRemove(d, true)}>
                Remove + files
              </button>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}