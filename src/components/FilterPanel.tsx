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
  onChange: (filters: Filters) => void;
  sites: string[];
  kinds: string[];
}

export default function FilterPanel({ filters, onChange, sites, kinds }: Props) {
  const set = (patch: Partial<Filters>) => onChange({ ...filters, ...patch });
  return (
    <div className="filter-panel">
      <label>
        Site
        <select value={filters.site} onChange={(e) => set({ site: e.target.value })}>
          <option value="">All sites</option>
          {sites.map((s) => (
            <option key={s} value={s}>
              {s}
            </option>
          ))}
        </select>
      </label>
      <label>
        Type
        <select value={filters.kind} onChange={(e) => set({ kind: e.target.value })}>
          <option value="">All types</option>
          {kinds.map((k) => (
            <option key={k} value={k}>
              {k}
            </option>
          ))}
        </select>
      </label>
      <label>
        Words
        <input
          type="text"
          placeholder="all words must match"
          value={filters.words}
          onChange={(e) => set({ words: e.target.value })}
        />
      </label>
      <label className="checkbox-label">
        <input
          type="checkbox"
          checked={filters.verifiedOnly}
          onChange={(e) => set({ verifiedOnly: e.target.checked })}
        />
        Verified only
      </label>
      <label className="checkbox-label">
        <input
          type="checkbox"
          checked={filters.adult}
          onChange={(e) => set({ adult: e.target.checked })}
        />
        Adult
      </label>
      <button className="btn subtle" onClick={() => onChange(EMPTY_FILTERS)}>
        Reset
      </button>
    </div>
  );
}