import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../api";
import type { DownloadInfo } from "../types";
import { formatBytes } from "../format";
import {
  CompassRoseWatermark,
  DownloadIcon,
  FolderIcon,
  PauseIcon,
  PlayIcon,
  TrashIcon,
  UploadIcon,
} from "./Icons";

interface Props {
  onToast: (message: string) => void;
  onActiveCountChange?: (count: number) => void;
  onExplore?: () => void;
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
  resolving: "Fetching metadata",
  initializing: "Initializing",
  downloading: "Downloading",
  seeding: "Seeding",
  paused: "Paused",
  error: "Error",
};

export default function DownloadsView({ onToast, onActiveCountChange, onExplore }: Props) {
  const [downloads, setDownloads] = useState<DownloadInfo[]>([]);
  const [loaded, setLoaded] = useState(false);
  const aliveRef = useRef(true);
  const inFlightRef = useRef(false);

  const refresh = useCallback(async () => {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    try {
      const list = await api.listDownloads();
      if (!aliveRef.current) return;
      setDownloads(list);
      setLoaded(true);
      if (onActiveCountChange) {
        const active = list.filter(
          (d) => d.state === "downloading" || d.state === "resolving" || d.state === "initializing",
        ).length;
        onActiveCountChange(active);
      }
    } catch {
      if (aliveRef.current) setLoaded(true);
    } finally {
      inFlightRef.current = false;
    }
  }, [onActiveCountChange]);

  useEffect(() => {
    aliveRef.current = true;
    refresh();
    const timer = window.setInterval(refresh, 2000);
    return () => {
      aliveRef.current = false;
      window.clearInterval(timer);
    };
  }, [refresh]);

  const totals = useMemo(() => {
    let down = 0;
    let up = 0;
    let seeding = 0;
    for (const d of downloads) {
      down += d.download_bps;
      up += d.upload_bps;
      if (d.state === "seeding") seeding += 1;
    }
    return { down, up, seeding };
  }, [downloads]);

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
      deleteFiles ? "Removed and files deleted" : "Removed from Cargo Hold",
    );
  };

  return (
    <div className="downloads-view">
      <div className="view-header">
        <div>
          <h2 className="view-title">Cargo Hold</h2>
          <p className="view-subtitle">
            {downloads.length === 0
              ? "Active downloads and seeding transfers."
              : `${downloads.length} ${downloads.length === 1 ? "transfer" : "transfers"} · ${totals.seeding} seeding`}
          </p>
        </div>

        {downloads.length > 0 && (
          <div className="telemetry-strip">
            <div className="telemetry-pill down">
              <DownloadIcon size={13} />
              <span>{formatBytes(totals.down)}/s</span>
            </div>
            <div className="telemetry-pill up">
              <UploadIcon size={13} />
              <span>{formatBytes(totals.up)}/s</span>
            </div>
          </div>
        )}
      </div>

      {loaded && downloads.length === 0 && (
        <div className="empty-state">
          <CompassRoseWatermark className="empty-compass" />
          <h3>The hold is empty</h3>
          <p>
            Start a download from the Harbor or your Vault — completed torrents continue seeding seamlessly.
          </p>
          {onExplore && (
            <button className="btn primary" onClick={onExplore}>
              Search the Harbor
            </button>
          )}
        </div>
      )}

      <div className="dl-list">
        {downloads.map((d) => {
          const pct = Math.min(100, Math.max(0, d.progress * 100));
          return (
            <div key={d.id} className={`dl-card card-state-${d.state}`}>
              <div className="dl-card-head">
                <span className="dl-name" title={d.name}>
                  {d.name}
                </span>
                <span className={`dl-state state-${d.state}`}>
                  <span className="dl-state-dot" />
                  {STATE_LABEL[d.state]}
                </span>
              </div>

              <div
                className={`dl-progress ${d.state === "resolving" ? "indeterminate" : ""}`}
                role="progressbar"
                aria-valuenow={Math.round(pct)}
                aria-valuemin={0}
                aria-valuemax={100}
              >
                <div style={{ width: d.state === "resolving" ? "35%" : `${pct.toFixed(1)}%` }} />
              </div>

              <div className="dl-meta">
                {d.state === "resolving" ? (
                  <span className="dl-resolving-note">Looking for peers &amp; DHT metadata…</span>
                ) : (
                  <>
                    <span className="mono">
                      {formatBytes(d.downloaded_bytes)} / {formatBytes(d.total_bytes)}
                    </span>
                    <span className="mono dl-pct">{pct.toFixed(1)}%</span>
                    <span className="mono dl-speed-down">
                      <DownloadIcon size={12} /> {formatBytes(d.download_bps)}/s
                    </span>
                    <span className="mono dl-speed-up">
                      <UploadIcon size={12} /> {formatBytes(d.upload_bps)}/s
                    </span>
                    <span className="mono">
                      ETA {d.finished ? "Done" : formatEta(d.eta_seconds)}
                    </span>
                  </>
                )}
              </div>

              {d.error && <div className="dl-error">{d.error}</div>}

              <div className="dl-actions">
                {d.state === "resolving" ? (
                  <button
                    type="button"
                    className="btn danger"
                    onClick={() => act(() => api.removeDownload(d.id, false), "Cancelled")}
                  >
                    Cancel
                  </button>
                ) : (
                  <>
                    {d.state !== "error" &&
                      (d.paused ? (
                        <button
                          type="button"
                          className="btn"
                          onClick={() => act(() => api.resumeDownload(d.id), "Resumed")}
                        >
                          <PlayIcon size={13} /> Resume
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn"
                          onClick={() => act(() => api.pauseDownload(d.id), "Paused")}
                        >
                          <PauseIcon size={13} /> Pause
                        </button>
                      ))}
                    {d.output_folder && (
                      <button
                        type="button"
                        className="btn"
                        onClick={() =>
                          api.revealPath(d.output_folder).catch((e) => onToast(String(e)))
                        }
                      >
                        <FolderIcon size={13} /> Open folder
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn danger"
                      onClick={() => onRemove(d, false)}
                    >
                      Remove
                    </button>
                    {d.total_bytes > 0 && (
                      <button
                        type="button"
                        className="btn danger"
                        onClick={() => onRemove(d, true)}
                      >
                        <TrashIcon size={13} /> Remove + files
                      </button>
                    )}
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
