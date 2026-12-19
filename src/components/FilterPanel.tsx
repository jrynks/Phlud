import { FilterIcon } from "./Icons";

export interface Filters {
  site: string;
  kind: string;
  verifiedOnly: boolean;
  words: string;
  adult: boolean;
}

export const EMPTY_FILTERS: Filters = {
  site: "",
  kind: "",
  verifiedOnly: false,
  words: "",
  adult: false,
};

interface Props {
  filters: Filters;
  defaultAdult?: boolean;
  onChange: (filters: Filters) => void;
  sites: string[];
  kinds: string[];
}

export default function FilterPanel({
  filters,
  defaultAdult = false,
  onChange,
  sites,
  kinds,
}: Props) {
  const set = (patch: Partial<Filters>) => onChange({ ...filters, ...patch });
  const hasFilters =
    filters.site !== "" ||
    filters.kind !== "" ||
    filters.verifiedOnly ||
    filters.words.trim() !== "" ||
    filters.adult !== defaultAdult;

  return (
    <div className="filter-panel">
      <div className="filter-lead" title="Filter results">
        <FilterIcon size={14} />
      </div>

      <label className="filter-field">
        <span>Port</span>
        <select value={filters.site} onChange={(e) => set({ site: e.target.value })}>
          <option value="">All ports</option>
          {sites.map((s) => (
            <option key={s} value={s}>
              {s}
            </option>
          ))}
        </select>
      </label>

      <label className="filter-field">
        <span>Type</span>
        <select value={filters.kind} onChange={(e) => set({ kind: e.target.value })}>
          <option value="">All types</option>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {k}
            </option>
          ))}
        </select>
      </label>

      <label className="filter-field filter-words">
        <span>Contains</span>
        <input
          type="text"
          placeholder="Filter words…"
          value={filters.words}
          onChange={(e) => set({ words: e.target.value })}
        />
      </label>

      <div className="filter-toggles">
        <button
          type="button"
          className={`filter-pill ${filters.verifiedOnly ? "active" : ""}`}
          onClick={() => set({ verifiedOnly: !filters.verifiedOnly })}
          aria-pressed={filters.verifiedOnly}
        >
          Verified
        </button>
        <button
          type="button"
          className={`filter-pill ${filters.adult ? "active" : ""}`}
          onClick={() => set({ adult: !filters.adult })}
          aria-pressed={filters.adult}
        >
          18+
        </button>
      </div>

      {hasFilters && (
        <button
          type="button"
          className="btn subtle filter-reset"
          onClick={() => onChange({ ...EMPTY_FILTERS, adult: defaultAdult })}
        >
          Reset
        </button>
      )}
    </div>
  );
}
