import { useEffect, useRef } from "react";
import type { SortOrder, Torrent } from "../types";
import { formatAge, formatBytes, formatCount } from "../format";
import {
  BookmarkIcon,
  DownloadIcon,
  MagnetIcon,
  SpinnerIcon,
  VerifiedIcon,
} from "./Icons";

export interface RowActions {
  onSave: (t: Torrent) => void;
  isSaved: (t: Torrent) => boolean;
  onDownload?: (t: Torrent) => void;
  onCopyMagnet?: (t: Torrent) => void;
  resolvingId?: string | null;
  copyingId?: string | null;
}

interface Props extends RowActions {
  torrents: Torrent[];
  sort: SortOrder;
  sortAsc: boolean;
  onSort: (sort: SortOrder) => void;
  loading?: boolean;
  resetScrollKey?: string;
}

const COLUMNS: { label: string; sort?: SortOrder; className?: string }[] = [
  { label: "Name" },
  { label: "Size", sort: 3, className: "num-col" },
  { label: "Seeds", sort: 0, className: "num-col" },
  { label: "Leechs", sort: 1, className: "num-col" },
  { label: "Age", sort: 2, className: "num-col" },
  { label: "Port" },
  { label: "Type" },
];

function seedHealth(seeders: number): "high" | "mid" | "low" {
  if (seeders >= 20) return "high";
  if (seeders >= 5) return "mid";
  return "low";
}

export default function ResultsTable({
  torrents,
  sort,
  sortAsc,
  onSort,
  onSave,
  onDownload,
  onCopyMagnet,
  resolvingId,
  copyingId,
  isSaved,
  loading,
  resetScrollKey,
}: Props) {
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (wrapRef.current) {
      wrapRef.current.scrollTop = 0;
    }
  }, [resetScrollKey]);

  return (
    <div className="results-table-wrap" ref={wrapRef}>
      <table className="results-table">
        <thead>
          <tr>
            {COLUMNS.map((col) => (
              <th key={col.label} className={col.className}>
                {col.sort !== undefined ? (
                  <button
                    type="button"
                    className={`th-sort ${sort === col.sort ? "active" : ""}`}
                    onClick={() => onSort(col.sort as SortOrder)}
                    title="Sort by this column"
                  >
                    <span>{col.label}</span>
                    {sort === col.sort && (
                      <span className="sort-arrow">{sortAsc ? "▲" : "▼"}</span>
                    )}
                  </button>
                ) : (
                  col.label
                )}
              </th>
            ))}
            <th className="actions-col">Actions</th>
          </tr>
        </thead>
        <tbody>
          {torrents.map((t, i) => {
            const saved = isSaved(t);
            const isResolving = resolvingId === t.id;
            const isCopying = copyingId === t.id;
            return (
              <tr key={t.id || i} className={t.adult ? "adult-row" : ""}>
                <td className="name-cell" title={t.name}>
                  <div className="name-wrap">
                    {t.verified && (
                      <span className="badge verified" title="Verified uploader">
                        <VerifiedIcon size={12} />
                      </span>
                    )}
                    {t.adult && (
                      <span className="badge adult" title="Adult content">
                        18+
                      </span>
                    )}
                    <span className="torrent-name">{t.name}</span>
                  </div>
                </td>
                <td className="num">{formatBytes(t.size)}</td>
                <td
                  className={`num seeds seeds-${seedHealth(t.seeders)}${
                    t.live_checked ? " seeds-verified" : ""
                  }${t.live_checked && t.seeders === 0 ? " seeds-dead" : ""}`}
                  title={
                    t.live_checked
                      ? `Live verified: ${t.seeders} seeders / ${t.leechers} leechers (${t.trackers_responded ?? 1} tracker${(t.trackers_responded ?? 1) === 1 ? "" : "s"} responded)`
                      : "Reported by indexer (not yet verified)"
                  }
                >
                  <span className="seed-dot" aria-hidden="true" />
                  {formatCount(t.seeders)}
                </td>
                <td className="num leechs">{formatCount(t.leechers)}</td>
                <td className="num age-cell">{formatAge(t.age)}</td>
                <td>
                  {t.site ? <span className="meta-pill site-pill">{t.site}</span> : "—"}
                </td>
                <td>
                  {t.kind ? <span className="meta-pill kind-pill">{t.kind}</span> : "—"}
                </td>
                <td className="actions-cell">
                  <div className="row-actions">
                    {onDownload && (
                      <button
                        type="button"
                        className="icon-btn primary-action"
                        title={isResolving ? "Resolving magnet…" : "Download torrent"}
                        disabled={resolvingId !== null && resolvingId !== undefined}
                        onClick={() => onDownload(t)}
                      >
                        {isResolving ? <SpinnerIcon size={15} /> : <DownloadIcon size={15} />}
                      </button>
                    )}
                    {onCopyMagnet && (
                      <button
                        type="button"
                        className="icon-btn"
                        title={isCopying ? "Fetching magnet…" : "Copy magnet link"}
                        disabled={copyingId !== null && copyingId !== undefined}
                        onClick={() => onCopyMagnet(t)}
                      >
                        {isCopying ? <SpinnerIcon size={15} /> : <MagnetIcon size={15} />}
                      </button>
                    )}
                    <button
                      type="button"
                      className={`icon-btn ${saved ? "saved" : ""}`}
                      title={saved ? "Remove from Vault" : "Stow in Vault"}
                      onClick={() => onSave(t)}
                    >
                      <BookmarkIcon size={15} filled={saved} />
                    </button>
                  </div>
                </td>
              </tr>
            );
          })}
          {torrents.length === 0 && !loading && (
            <tr>
              <td colSpan={8} className="empty-cell">
                No matching torrents found on these waters.
              </td>
            </tr>
          )}
        </tbody>
      </table>
      {loading && (
        <div className="loading-bar">
          <SpinnerIcon size={14} />
          <span>Scanning ports…</span>
        </div>
      )}
    </div>
  );
}
