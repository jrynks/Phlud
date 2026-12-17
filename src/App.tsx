import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api } from "./api";
import type { DownloadTag, Settings, SortOrder, Torrent } from "./types";
import { BROWSE_CARDS, SORT_NAMES } from "./types";
import ResultsTable from "./components/ResultsTable";
import FilterPanel, { EMPTY_FILTERS, type Filters } from "./components/FilterPanel";
import SettingsPage from "./components/SettingsPage";
import DownloadsView from "./components/DownloadsView";
import DownloadDialog from "./components/DownloadDialog";
import "./App.css";

type View = "search" | "saved" | "downloads" | "settings";

interface ResultsState {
  mode: "search" | "browse";
  query: string;
  cardIndex: number; // -1 for search, else BROWSE_CARDS index
  session: string;
  page: number;
  torrents: Torrent[];
  hasMore: boolean;
  loading: boolean;
  error: string | null;
}

const INITIAL_RESULTS: ResultsState = {
  mode: "search",
  query: "",
  cardIndex: -1,
  session: "",
  page: 0,
  torrents: [],
  hasMore: false,
  loading: false,
  error: null,
};

/** Compare helpers for the five sort orders. */
function compare(a: Torrent, b: Torrent, sort: SortOrder): number {
  switch (sort) {
    case 0:
      return b.seeders - a.seeders;
    case 1:
      return b.leechers - a.leechers;
    case 2:
      // Newest first: smaller age = newer. Unknown ages sink.
      return (
        (a.age < 0 ? Number.MAX_SAFE_INTEGER : a.age) -
        (b.age < 0 ? Number.MAX_SAFE_INTEGER : b.age)
      );
    case 3:
      return b.size - a.size;
    case 4:
      return a.size - b.size;
  }
}

export default function App() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [view, setView] = useState<View>("search");
  const [query, setQuery] = useState("");
  const [suggestions, setSuggestions] = useState<string[]>([]);
  const [showSuggestions, setShowSuggestions] = useState(false);
  const [searchFocused, setSearchFocused] = useState(false);
  const [suggIndex, setSuggIndex] = useState(-1);
  const [results, setResults] = useState<ResultsState>(INITIAL_RESULTS);
  const [filters, setFilters] = useState<Filters>(EMPTY_FILTERS);
  const [sort, setSort] = useState<SortOrder>(0);
  const [sortAsc, setSortAsc] = useState(false);
  const [saved, setSaved] = useState<Torrent[]>([]);
  const [online, setOnline] = useState(true);
  const [toast, setToast] = useState<string | null>(null);
  const [downloadTarget, setDownloadTarget] = useState<{ torrent: Torrent; magnet: string } | null>(
    null,
  );
  const searchInputRef = useRef<HTMLInputElement>(null);
  const toastTimer = useRef<number | undefined>(undefined);
  const suggTimer = useRef<number | undefined>(undefined);

  const showToast = useCallback((message: string) => {
    setToast(message);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 2500);
  }, []);

  // ---- Startup: load settings + saved list -------------------------------
  useEffect(() => {
    api.getSettings().then((s) => {
      setSettings(s);
      setSort((s.sort as SortOrder) ?? 0);
    });
    api.listSaved().then(setSaved);
  }, []);

  // ---- Theme & text size --------------------------------------------------
  useEffect(() => {
    if (!settings) return;
    const apply = () => {
      const systemDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
      const dark =
        settings.theme === "dark" || (settings.theme === "system" && systemDark);
      document.documentElement.dataset.theme = dark ? "dark" : "light";
      document.documentElement.dataset.textsize = String(settings.text_size);
    };
    apply();
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [settings]);

  // ---- Remember discovered torrent sites (for Settings → Sources) --------
  useEffect(() => {
    if (!settings) return;
    const found = results.torrents.map((t) => t.site).filter(Boolean);
    const hidden = new Set(settings.hidden_sites);
    const missing = [
      ...new Set(found.filter((s) => !settings.known_sites.includes(s) && !hidden.has(s))),
    ];
    if (missing.length > 0) {
      const next = {
        ...settings,
        known_sites: [...new Set([...settings.known_sites, ...missing])].sort(),
      };
      setSettings(next);
      api.setSettings(next).catch(() => undefined);
    }
  }, [results.torrents, settings]);

  // ---- Online / offline ---------------------------------------------------
  useEffect(() => {
    const up = () => setOnline(true);
    const down = () => setOnline(false);
    setOnline(navigator.onLine);
    window.addEventListener("online", up);
    window.addEventListener("offline", down);
    return () => {
      window.removeEventListener("online", up);
      window.removeEventListener("offline", down);
    };
  }, []);

  // ---- Keyboard shortcuts --------------------------------------------------
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const typing = ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName);
      if (e.key === "/" && !typing) {
        e.preventDefault();
        setView("search");
        searchInputRef.current?.focus();
      }
      if (e.key === "Escape") {
        setShowSuggestions(false);
        (document.activeElement as HTMLElement)?.blur();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const updateSettings = useCallback(
    (next: Settings) => {
      setSettings(next);
      api.setSettings(next).catch((e) => showToast(String(e)));
    },
    [showToast],
  );

  // ---- Search ---------------------------------------------------------------
  const fetchPage = useCallback(
    async (state: ResultsState, page: number, append: boolean) => {
      setResults((r) => ({ ...r, loading: true, error: null }));
      try {
        const adult = settings?.adult_results ?? false;
        const reply =
          state.mode === "search"
            ? await api.search(state.query, state.session, page, adult)
            : await api.browse(
                BROWSE_CARDS[state.cardIndex].topList,
                state.session,
                page,
                adult,
              );
        setResults((r) => ({
          ...r,
          torrents: append ? [...r.torrents, ...reply.torrents] : reply.torrents,
          page,
          hasMore: reply.has_more,
          loading: false,
          error: null,
        }));
      } catch (e) {
        setResults((r) => ({ ...r, loading: false, error: String(e) }));
      }
    },
    [settings],
  );

  const startSearch = useCallback(
    async (q: string) => {
      const clean = q.trim();
      if (!clean) return;
      setQuery(clean);
      setShowSuggestions(false);
      setView("search");
      setSort((settings?.sort as SortOrder) ?? 0);
      const session = await api.newSession();
      const state: ResultsState = {
        ...INITIAL_RESULTS,
        mode: "search",
        query: clean,
        session,
        loading: true,
      };
      setResults(state);
      if (settings?.remember_searches) {
        api.addRecent(clean).catch(() => undefined);
      }
      // Search pages are 0-indexed (verified live: page 0 returns the first batch).
      await fetchPage(state, 0, false);
    },
    [fetchPage, settings],
  );

  const startBrowse = useCallback(
    async (cardIndex: number) => {
      const card = BROWSE_CARDS[cardIndex];
      setView("search");
      setQuery("");
      setSort(card.sort);
      setSortAsc(false);
      const session = await api.newSession();
      const state: ResultsState = {
        ...INITIAL_RESULTS,
        mode: "browse",
        cardIndex,
        session,
        loading: true,
      };
      setResults(state);
      await fetchPage(state, 0, false);
    },
    [fetchPage],
  );

  const loadMore = useCallback(() => {
    if (results.loading || !results.hasMore) return;
    fetchPage(results, results.page + 1, true);
  }, [results, fetchPage]);

  // Auto-retry once back online (mirrors the original app's reconnect behaviour).
  const retryRef = useRef(results);
  retryRef.current = results;
  useEffect(() => {
    if (online) {
      const r = retryRef.current;
      if (r.error && !r.loading) {
        fetchPage(r, r.page, r.page > 0);
      }
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [online]);

  // ---- Suggestions (150ms debounce, max 6) ----------------------------------
  const onQueryChange = (value: string) => {
    setQuery(value);
    setSuggIndex(-1);
    window.clearTimeout(suggTimer.current);
    if (!settings?.suggestions || value.trim().length === 0) {
      setSuggestions([]);
      setShowSuggestions(false);
      return;
    }
    suggTimer.current = window.setTimeout(async () => {
      try {
        const list = await api.suggestions(value.trim());
        setSuggestions(list);
        setShowSuggestions(list.length > 0);
      } catch {
        setSuggestions([]);
      }
    }, 150);
  };

  const onSearchKeyDown = (e: React.KeyboardEvent) => {
    if (showSuggestions && suggestions.length > 0) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setSuggIndex((i) => (i + 1) % suggestions.length);
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        setSuggIndex((i) => (i <= 0 ? suggestions.length - 1 : i - 1));
        return;
      }
      if (e.key === "Enter" && suggIndex >= 0) {
        e.preventDefault();
        startSearch(suggestions[suggIndex]);
        return;
      }
    }
    if (e.key === "Enter") {
      startSearch(query);
    }
  };

  // ---- Filtering & sorting ----------------------------------------------------
  const disabledSites = useMemo(
    () => new Set(settings?.disabled_sites ?? []),
    [settings],
  );

  const sites = useMemo(
    () =>
      [
        ...new Set(
          results.torrents.map((t) => t.site).filter((s) => s && !disabledSites.has(s)),
        ),
      ].sort(),
    [results.torrents, disabledSites],
  );
  const kinds = useMemo(
    () => [...new Set(results.torrents.map((t) => t.kind).filter(Boolean))].sort(),
    [results.torrents],
  );

  const visible = useMemo(() => {
    let list = results.torrents;
    if (disabledSites.size > 0) list = list.filter((t) => !disabledSites.has(t.site));
    if (filters.site) list = list.filter((t) => t.site === filters.site);
    if (filters.kind) list = list.filter((t) => t.kind === filters.kind);
    if (filters.verifiedOnly) list = list.filter((t) => t.verified);
    if (!filters.adult) list = list.filter((t) => !t.adult);
    const words = filters.words
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean);
    if (words.length > 0) {
      list = list.filter((t) => {
        const name = t.name.toLowerCase();
        return words.every((w) => name.includes(w));
      });
    }
    const sorted = [...list].sort((a, b) => compare(a, b, sort));
    return sortAsc && sort !== 2 ? sorted.reverse() : sorted;
  }, [results.torrents, filters, sort, sortAsc, disabledSites]);

  const onColumnSort = (next: SortOrder) => {
    if (next === sort) {
      setSortAsc((a) => !a);
    } else {
      setSort(next);
      setSortAsc(false);
    }
  };

  // ---- Magnet / save actions ----------------------------------------------------
  const savedIds = useMemo(() => new Set(saved.map((t) => t.id)), [saved]);

  const resolveMagnet = async (t: Torrent): Promise<string> => {
    if (t.magnet) return t.magnet;
    return api.fetchMagnet(t.page, t.site);
  };

  const onStartDownload = async (t: Torrent) => {
    try {
      const magnet = await resolveMagnet(t);
      setDownloadTarget({ torrent: t, magnet });
    } catch (e) {
      showToast(`Could not resolve magnet: ${e}`);
    }
  };

  const onCreateDownloadTag = (tag: DownloadTag) => {
    if (!settings) return;
    updateSettings({
      ...settings,
      download_tags: [
        ...settings.download_tags.filter((t) => t.name !== tag.name),
        tag,
      ],
    });
  };

  const onToggleSave = async (t: Torrent) => {
    try {
      if (savedIds.has(t.id)) {
        setSaved(await api.removeSaved(t.id));
        showToast("Removed from saved");
      } else {
        setSaved(await api.addSaved(t));
        showToast("Saved");
      }
    } catch (e) {
      showToast(String(e));
    }
  };

  const onRemoveSaved = async (t: Torrent) => {
    try {
      setSaved(await api.removeSaved(t.id));
    } catch (e) {
      showToast(String(e));
    }
  };

  const clearRecent = async () => {
    if (settings) {
      const recentList = await api.clearRecent();
      setSettings({ ...settings, recent: recentList });
    }
  };

  // ---- Render --------------------------------------------------------------------
  if (!settings) {
    return <div className="app-loading">Loading Phlud…</div>;
  }

  const recent = settings.remember_searches ? settings.recent : [];

  return (
    <div className="app">
      <header className="topbar">
        <span className="logo">🌀 Phlud</span>
        <nav>
          <button
            className={view === "search" ? "nav-btn active" : "nav-btn"}
            onClick={() => setView("search")}
          >
            Search
          </button>
          <button
            className={view === "saved" ? "nav-btn active" : "nav-btn"}
            onClick={() => setView("saved")}
          >
            Saved{saved.length > 0 ? ` (${saved.length})` : ""}
          </button>
          <button
            className={view === "downloads" ? "nav-btn active" : "nav-btn"}
            onClick={() => setView("downloads")}
          >
            Downloads
          </button>
          <button
            className={view === "settings" ? "nav-btn active" : "nav-btn"}
            onClick={() => setView("settings")}
          >
            Settings
          </button>
        </nav>
      </header>

      {!online && (
        <div className="banner offline">
          You are offline. Phlud will search again as soon as you are back online.
        </div>
      )}

      {view === "search" && (
        <main>
          <div className="search-row">
            <div className="search-box">
              <input
                ref={searchInputRef}
                type="text"
                placeholder="Search torrents…"
                value={query}
                autoComplete="off"
                onChange={(e) => onQueryChange(e.target.value)}
                onKeyDown={onSearchKeyDown}
                onFocus={() => {
                  setSearchFocused(true);
                  setShowSuggestions(suggestions.length > 0);
                }}
                onBlur={() =>
                  window.setTimeout(() => {
                    setShowSuggestions(false);
                    setSearchFocused(false);
                  }, 150)
                }
              />
              <span className="kbd-hint" aria-hidden="true">
                <kbd>/</kbd>
              </span>
              {showSuggestions && (
                <ul className="suggestions">
                  {suggestions.map((s, i) => (
                    <li
                      key={s}
                      className={i === suggIndex ? "selected" : ""}
                      onMouseDown={() => startSearch(s)}
                    >
                      {s}
                    </li>
                  ))}
                </ul>
              )}
              {!showSuggestions &&
                searchFocused &&
                query.trim() === "" &&
                recent.length > 0 && (
                <div className="recent-searches">
                  <div className="recent-header">
                    <span>Recent searches</span>
                    <button className="btn subtle" onClick={clearRecent}>
                      Clear
                    </button>
                  </div>
                  <div className="recent-chips">
                    {recent.map((r) => (
                      <button key={r} className="chip" onMouseDown={() => startSearch(r)}>
                        {r}
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
            <button
              className="btn primary"
              onClick={() => startSearch(query)}
              disabled={results.loading || query.trim() === ""}
            >
              Search
            </button>
          </div>

          <div className="browse-cards">
            {BROWSE_CARDS.map((card, i) => (
              <button
                key={card.title}
                className={`browse-card ${
                  results.mode === "browse" && results.cardIndex === i ? "active" : ""
                }`}
                onClick={() => startBrowse(i)}
              >
                <span className="browse-icon">{card.icon}</span>
                <span className="browse-title">{card.title}</span>
                <span className="browse-subtitle">{card.subtitle}</span>
              </button>
            ))}
          </div>

          {results.error && (
            <div className="banner error">
              {results.error}{" "}
              <button
                className="btn subtle"
                onClick={() => fetchPage(results, results.page, results.page > 0)}
              >
                Retry
              </button>
            </div>
          )}

          {results.torrents.length > 0 && (
            <>
              <FilterPanel filters={filters} onChange={setFilters} sites={sites} kinds={kinds} />
              <div className="results-header">
                <span>
                  {results.mode === "search"
                    ? `Results for “${results.query}”`
                    : BROWSE_CARDS[results.cardIndex].title}{" "}
                  — {visible.length} shown · sorted by {SORT_NAMES[sort]}
                  {sortAsc ? " ▲" : ""}
                </span>
              </div>
              <ResultsTable
                torrents={visible}
                sort={sort}
                sortAsc={sortAsc}
                onSort={onColumnSort}
                onSave={onToggleSave}
                onDownload={onStartDownload}
                isSaved={(t) => savedIds.has(t.id)}
                loading={results.loading}
              />
              {results.hasMore && (
                <div className="load-more-row">
                  <button className="btn" onClick={loadMore} disabled={results.loading}>
                    {results.loading ? "Loading…" : "Load more"}
                  </button>
                </div>
              )}
            </>
          )}

          {results.torrents.length === 0 && !results.loading && !results.error && (
            <div className="hint">
              Search across multiple torrent sites at once. Everything is free and
              unlimited — no account, no limits.
            </div>
          )}
        </main>
      )}

      {view === "saved" && (
        <main>
          <h2>Saved torrents</h2>
          {saved.length === 0 ? (
            <div className="hint">
              Nothing saved yet. Use the ☆ button on any result to keep it here.
            </div>
          ) : (
            <ResultsTable
              torrents={saved}
              sort={sort}
              sortAsc={sortAsc}
              onSort={onColumnSort}
              onSave={onToggleSave}
              onDownload={onStartDownload}
              isSaved={() => true}
            />
          )}
          {saved.length > 0 && (
            <div className="saved-actions">
              <button
                className="btn"
                onClick={() =>
                  api
                    .copyText(
                      saved
                        .map((t) => t.magnet || t.page)
                        .filter(Boolean)
                        .join("\n"),
                    )
                    .then(() => showToast("Saved links copied"))
                }
              >
                Copy all links
              </button>
              <button
                className="btn danger"
                onClick={async () => {
                  for (const t of [...saved]) await onRemoveSaved(t);
                  showToast("All removed");
                }}
              >
                Clear all
              </button>
            </div>
          )}
        </main>
      )}

      {view === "downloads" && (
        <main>
          <DownloadsView onToast={showToast} />
        </main>
      )}

      {view === "settings" && (
        <main>
          <SettingsPage settings={settings} onChange={updateSettings} />
        </main>
      )}

      {downloadTarget && settings && (
        <DownloadDialog
          torrent={downloadTarget.torrent}
          magnet={downloadTarget.magnet}
          defaultDir={settings.download_dir}
          tags={settings.download_tags}
          onCreateTag={onCreateDownloadTag}
          onToast={showToast}
          onStarted={() => {
            setDownloadTarget(null);
            setView("downloads");
          }}
          onClose={() => setDownloadTarget(null)}
        />
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}