import { useCallback, useEffect, useRef } from "react";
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
  hasMore?: boolean;
  hasError?: boolean;
  onLoadMore?: () => void;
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
  hasMore,
  hasError,
  onLoadMore,
  resetScrollKey,
}: Props) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const sentinelRef = useRef<HTMLDivElement>(null);
  const lastScrollTopRef = useRef(0);
  const loadStateRef = useRef({ hasMore, loading, hasError, onLoadMore });
  loadStateRef.current = { hasMore, loading, hasError, onLoadMore };

  const hasLoadHandler = Boolean(onLoadMore);

  useEffect(() => {
    if (wrapRef.current) {
      wrapRef.current.scrollTop = 0;
    }
    lastScrollTopRef.current = 0;
  }, [resetScrollKey]);

  const maybeLoadMore = useCallback(() => {
    const {
      hasMore: more,
      loading: busy,
      hasError: err,
      onLoadMore: trigger,
    } = loadStateRef.current;
    if (!more || busy || err || !trigger) return;
    trigger();
  }, []);

  useEffect(() => {
    const root = wrapRef.current;
    const sentinel = sentinelRef.current;
    if (!root || !sentinel || !hasMore || !hasLoadHandler) return;

    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0];
        if (!entry?.isIntersecting) return;
        if (root.scrollTop > 0 && root.scrollHeight > root.clientHeight) {
          maybeLoadMore();
        }
      },
      {
        root,
        rootMargin: "0px 0px 200px 0px",
        threshold: 0,
      },
    );

    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [hasMore, hasLoadHandler, maybeLoadMore]);

  const handleScroll = useCallback(() => {
    const el = wrapRef.current;
    if (!el) return;
    const prevTop = lastScrollTopRef.current;
    lastScrollTopRef.current = el.scrollTop;

    if (
      el.scrollTop > prevTop &&
      el.scrollHeight - el.scrollTop - el.clientHeight <= 200
    ) {
      maybeLoadMore();
    }
  }, [maybeLoadMore]);

  return (
    <div className="results-table-wrap" ref={wrapRef} onScroll={handleScroll}>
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
                <td className={`num seeds seeds-${seedHealth(t.seeders)}`}>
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
          <span>{torrents.length > 0 ? "Loading more results…" : "Scanning ports…"}</span>
        </div>
      )}
      {hasMore && hasLoadHandler && (
        <div ref={sentinelRef} className="scroll-sentinel" aria-hidden="true" />
      )}
    </div>
  );
}
