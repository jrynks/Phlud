import type { SortOrder, Torrent } from "../types";
import { formatAge, formatBytes, formatCount } from "../format";

export interface RowActions {
  onOpenMagnet: (t: Torrent) => void;
  onCopyMagnet: (t: Torrent) => void;
  onOpenPage: (t: Torrent) => void;
  onSave: (t: Torrent) => void;
  isSaved: (t: Torrent) => boolean;
  onDownload?: (t: Torrent) => void;
}

interface Props extends RowActions {
  torrents: Torrent[];
  sort: SortOrder;
  sortAsc: boolean;
  onSort: (sort: SortOrder) => void;
  loading?: boolean;
}

const COLUMNS: { label: string; sort?: SortOrder; className?: string }[] = [
  { label: "Name" },
  { label: "Size", sort: 3 },
  { label: "Seeds", sort: 0 },
  { label: "Leechs", sort: 1 },
  { label: "Age", sort: 2 },
  { label: "Site" },
  { label: "Type" },
];

export default function ResultsTable({
  torrents,
  sort,
  sortAsc,
  onSort,
  onOpenMagnet,
  onCopyMagnet,
  onOpenPage,
  onSave,
  onDownload,
  isSaved,
  loading,
}: Props) {
  return (
    <div className="results-table-wrap">
      <table className="results-table">
        <thead>
          <tr>
            {COLUMNS.map((col) => (
              <th key={col.label} className={col.className}>
                {col.sort !== undefined ? (
                  <button
                    className={`th-sort ${sort === col.sort ? "active" : ""}`}
                    onClick={() => onSort(col.sort as SortOrder)}
                    title="Sort by this column"
                  >
                    {col.label}
                    {sort === col.sort ? (sortAsc ? " ▲" : " ▼") : ""}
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
          {torrents.map((t, i) => (
            <tr key={t.id || i} className={t.adult ? "adult-row" : ""}>
              <td className="name-cell" title={t.name}>
                {t.verified && (
                  <span className="badge verified" title="Verified">✓</span>
                )}
                {t.adult && (
                  <span className="badge adult" title="Adult">18+</span>
                )}
                <span className="torrent-name">{t.name}</span>
              </td>
              <td className="num">{formatBytes(t.size)}</td>
              <td className="num seeds">{formatCount(t.seeders)}</td>
              <td className="num leechs">{formatCount(t.leechers)}</td>
              <td className="num">{formatAge(t.age)}</td>
              <td>{t.site}</td>
              <td>{t.kind}</td>
              <td className="actions-cell">
                {onDownload && (
                  <button
                    className="icon-btn"
                    title="Download torrent"
                    onClick={() => onDownload(t)}
                  >
                    ⬇
                  </button>
                )}
                <button
                  className="icon-btn"
                  title="Open magnet link"
                  onClick={() => onOpenMagnet(t)}
                >
                  🧲
                </button>
                <button
                  className="icon-btn"
                  title="Copy magnet link"
                  onClick={() => onCopyMagnet(t)}
                >
                  📋
                </button>
                <button
                  className="icon-btn"
                  title="Open source page"
                  onClick={() => onOpenPage(t)}
                >
                  🌐
                </button>
                <button
                  className={`icon-btn ${isSaved(t) ? "saved" : ""}`}
                  title={isSaved(t) ? "Remove from saved" : "Save torrent"}
                  onClick={() => onSave(t)}
                >
                  {isSaved(t) ? "★" : "☆"}
                </button>
              </td>
            </tr>
          ))}
          {torrents.length === 0 && !loading && (
            <tr>
              <td colSpan={8} className="empty-cell">
                No results.
              </td>
            </tr>
          )}
        </tbody>
      </table>
      {loading && <div className="loading-bar">Loading…</div>}
    </div>
  );
}