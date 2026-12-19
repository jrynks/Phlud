import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import type { BrowseCardIcon, DownloadTag, Settings, SortOrder, Torrent } from "./types";
import { BROWSE_CARDS, SORT_NAMES } from "./types";
import ResultsTable from "./components/ResultsTable";
import FilterPanel, { EMPTY_FILTERS, type Filters } from "./components/FilterPanel";
import SettingsPage from "./components/SettingsPage";
import DownloadsView from "./components/DownloadsView";
import DownloadDialog from "./components/DownloadDialog";
import {
  AnchorIcon,
  BookmarkIcon,
  CalendarIcon,
  ClockIcon,
  CloseIcon,
  CompassIcon,
  CompassRoseWatermark,
  CopyIcon,
  FlameIcon,
  HelmIcon,
  MoonIcon,
  SearchIcon,
  SpinnerIcon,
  SunIcon,
  TrashIcon,
  TrendIcon,
} from "./components/Icons";
import tortugaEmblem from "./assets/tortuga-emblem.webp";
import tortugaHarbor from "./assets/tortuga-harbor.webp";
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
  fetchedAdult: boolean;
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
  fetchedAdult: false,
};

/** Compare helpers for the five sort orders, keeping unknown ages last. */
function compare(a: Torrent, b: Torrent, sort: SortOrder, asc: boolean): number {
  if (sort === 2) {
    if (a.age < 0 && b.age < 0) return 0;
    if (a.age < 0) return 1;
    if (b.age < 0) return -1;
    return asc ? b.age - a.age : a.age - b.age;
  }
  let diff = 0;
  switch (sort) {
    case 0:
      diff = b.seeders - a.seeders;
      break;
    case 1:
      diff = b.leechers - a.leechers;
      break;
    case 3:
      diff = b.size - a.size;
      break;
    case 4:
      diff = a.size - b.size;
      break;
  }
  return asc ? -diff : diff;
}

/** Deduplicate torrents by non-empty id while preserving order. */
function dedupeTorrents(list: Torrent[]): Torrent[] {
  const seen = new Set<string>();
  return list.filter((t) => {
    if (!t.id) return true;
    if (seen.has(t.id)) return false;
    seen.add(t.id);
    return true;
  });
}

function BrowseIcon({ icon, size = 18 }: { icon: BrowseCardIcon; size?: number }) {
  switch (icon) {
    case "flame":
      return <FlameIcon size={size} />;
    case "trend":
      return <TrendIcon size={size} />;
    case "calendar":
      return <CalendarIcon size={size} />;
    case "clock":
      return <ClockIcon size={size} />;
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
  const [savedSort, setSavedSort] = useState<SortOrder>(0);
  const [savedSortAsc, setSavedSortAsc] = useState(false);
  const [saved, setSaved] = useState<Torrent[]>([]);
  const [activeDownloads, setActiveDownloads] = useState(0);
  const [online, setOnline] = useState(true);
  const [toast, setToast] = useState<string | null>(null);
  const [resolvedDark, setResolvedDark] = useState(true);
  const [downloadTarget, setDownloadTarget] = useState<{ torrent: Torrent; magnet: string } | null>(
    null,
  );
  const [resolvingId, setResolvingId] = useState<string | null>(null);
  const [copyingId, setCopyingId] = useState<string | null>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const toastTimer = useRef<number | undefined>(undefined);
  const suggTimer = useRef<number | undefined>(undefined);
  const fetchingRef = useRef(false);
  const activeSessionRef = useRef("");
  const pageCacheRef = useRef<Map<number, { torrents: Torrent[]; hasMore: boolean }>>(new Map());
  const [maxKnownPage, setMaxKnownPage] = useState(0);
  const [checkingPeers, setCheckingPeers] = useState(false);
  const peerCheckSeqRef = useRef(0);

  const showToast = useCallback((message: string) => {
    setToast(message);
    window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 2600);
  }, []);

  // ---- Startup: load settings + saved list -------------------------------
  useEffect(() => {
    api
      .getSettings()
      .then((s) => {
        setSettings(s);
        setSort((s.sort as SortOrder) ?? 0);
        setFilters((prev) => ({ ...prev, adult: s.adult_results }));
      })
      .catch(() => undefined);
    api
      .listSaved()
      .then(setSaved)
      .catch(() => undefined);
  }, []);

  // ---- System tray navigation events -------------------------------------
  useEffect(() => {
    const unlistenPromise = listen<string>("navigate", (event) => {
      const target = event.payload;
      if (
        target === "search" ||
        target === "saved" ||
        target === "downloads" ||
        target === "settings"
      ) {
        setView(target);
      }
    });
    return () => {
      unlistenPromise.then((unlisten) => unlisten()).catch(() => undefined);
    };
  }, []);

  // ---- Lightweight badge polling for active downloads --------------------
  // Skip while DownloadsView is mounted (it polls faster and updates the badge).
  useEffect(() => {
    if (view === "downloads") return;
    let alive = true;
    const poll = () => {
      api
        .listDownloads()
        .then((list) => {
          if (!alive) return;
          const active = list.filter(
            (d) => d.state === "downloading" || d.state === "resolving" || d.state === "initializing",
          ).length;
          setActiveDownloads(active);
        })
        .catch(() => undefined);
    };
    poll();
    const id = window.setInterval(poll, 5000);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [view]);

  // ---- Theme & text size --------------------------------------------------
  useEffect(() => {
    if (!settings) return;
    const apply = () => {
      const systemDark = window.matchMedia("(prefers-color-scheme: dark)").matches;
      const dark =
        settings.theme === "dark" || (settings.theme === "system" && systemDark);
      setResolvedDark(dark);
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
        window.setTimeout(() => searchInputRef.current?.focus(), 0);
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
      setSettings((prev) => {
        if (prev && prev.adult_results !== next.adult_results) {
          setFilters((f) => ({ ...f, adult: next.adult_results }));
        }
        return next;
      });
      api.setSettings(next).catch((e) => showToast(String(e)));
    },
    [showToast],
  );

  const toggleQuickTheme = () => {
    if (!settings) return;
    updateSettings({ ...settings, theme: resolvedDark ? "light" : "dark" });
  };

  // ---- Live UDP tracker peer verification (BEP 15) ------------------------
  const verifyPagePeers = useCallback(
    async (session: string, page: number, torrents: Torrent[], force = false) => {
      const hashes = torrents
        .filter((t) => /^[0-9a-fA-F]{40}$/.test(t.id) && (force || !t.live_checked))
        .sort((a, b) => b.seeders - a.seeders)
        .map((t) => t.id.toUpperCase())
        .slice(0, 300);
      if (hashes.length === 0) return;

      const seq = ++peerCheckSeqRef.current;
      setCheckingPeers(true);
      try {
        const stats = await api.checkPeers(hashes, force);
        if (peerCheckSeqRef.current !== seq || activeSessionRef.current !== session) {
          return;
        }
        const applyStats = (list: Torrent[]) =>
          list.map((t) => {
            const key = t.id.toUpperCase();
            const live = stats[key];
            if (!live) return t;
            return {
              ...t,
              seeders: live.seeders,
              leechers: live.leechers,
              live_checked: true,
              trackers_responded: live.trackers_responded,
            };
          });

        const cached = pageCacheRef.current.get(page);
        if (cached) {
          pageCacheRef.current.set(page, {
            ...cached,
            torrents: applyStats(cached.torrents),
          });
        }
        setResults((r) => {
          if (r.session !== session || r.page !== page) return r;
          return { ...r, torrents: applyStats(r.torrents) };
        });
      } catch {
        // Silent failure: keep indexer-reported counts if UDP trackers are blocked.
      } finally {
        if (peerCheckSeqRef.current === seq) {
          setCheckingPeers(false);
        }
      }
    },
    [],
  );

  // ---- Search (paginated with per-session page cache) -----------------------
  const fetchPage = useCallback(
    async (state: ResultsState, page: number, adultOverride?: boolean) => {
      if (page < 0) return;
      activeSessionRef.current = state.session;
      const adult = adultOverride ?? state.fetchedAdult;

      // Serve already-visited pages instantly from the session cache.
      const cached = pageCacheRef.current.get(page);
      if (cached && state.fetchedAdult === adult) {
        fetchingRef.current = false;
        setResults((r) => ({
          ...r,
          torrents: cached.torrents,
          page,
          hasMore: cached.hasMore,
          loading: false,
          error: null,
          fetchedAdult: adult,
        }));
        verifyPagePeers(state.session, page, cached.torrents, false);
        return;
      }

      fetchingRef.current = true;
      setCheckingPeers(false);
      peerCheckSeqRef.current += 1;
      setResults((r) => ({
        ...r,
        page,
        loading: true,
        error: null,
        fetchedAdult: adult,
      }));
      try {
        const reply =
          state.mode === "search"
            ? await api.search(state.query, state.session, page, adult)
            : await api.browse(
                BROWSE_CARDS[state.cardIndex].topList,
                state.session,
                page,
                adult,
              );
        if (activeSessionRef.current !== state.session) return;
        const deduped = dedupeTorrents(reply.torrents);
        const hasMore = reply.has_more && deduped.length > 0;
        pageCacheRef.current.set(page, { torrents: deduped, hasMore });
        setMaxKnownPage((prev) => Math.max(prev, page));
        setResults((r) => {
          if (r.session !== state.session) return r;
          return {
            ...r,
            torrents: deduped,
            page,
            hasMore,
            loading: false,
            error: null,
            fetchedAdult: adult,
          };
        });
        verifyPagePeers(state.session, page, deduped, false);
      } catch (e) {
        if (activeSessionRef.current !== state.session) return;
        setResults((r) =>
          r.session === state.session ? { ...r, loading: false, error: String(e) } : r,
        );
      } finally {
        if (activeSessionRef.current === state.session) {
          fetchingRef.current = false;
        }
      }
    },
    [verifyPagePeers],
  );

  const startSearch = useCallback(
    async (q: string, adultOverride?: boolean) => {
      const clean = q.trim();
      if (!clean) return;
      setQuery(clean);
      setShowSuggestions(false);
      setView("search");
      setSort((settings?.sort as SortOrder) ?? 0);
      setSortAsc(false);
      let session: string;
      try {
        session = await api.newSession();
      } catch (e) {
        showToast(String(e));
        return;
      }
      pageCacheRef.current.clear();
      setMaxKnownPage(0);
      const includeAdult = adultOverride ?? filters.adult;
      const state: ResultsState = {
        ...INITIAL_RESULTS,
        mode: "search",
        query: clean,
        session,
        loading: true,
        fetchedAdult: includeAdult,
      };
      setResults(state);
      if (settings?.remember_searches) {
        api
          .addRecent(clean)
          .then((recent) =>
            setSettings((prev) => (prev ? { ...prev, recent } : prev)),
          )
          .catch(() => undefined);
      }
      await fetchPage(state, 0, includeAdult);
    },
    [fetchPage, settings, filters.adult, showToast],
  );

  const startBrowse = useCallback(
    async (cardIndex: number, adultOverride?: boolean) => {
      const card = BROWSE_CARDS[cardIndex];
      setView("search");
      setQuery("");
      setSort(card.sort);
      setSortAsc(false);
      let session: string;
      try {
        session = await api.newSession();
      } catch (e) {
        showToast(String(e));
        return;
      }
      pageCacheRef.current.clear();
      setMaxKnownPage(0);
      const includeAdult = adultOverride ?? filters.adult;
      const state: ResultsState = {
        ...INITIAL_RESULTS,
        mode: "browse",
        cardIndex,
        session,
        loading: true,
        fetchedAdult: includeAdult,
      };
      setResults(state);
      await fetchPage(state, 0, includeAdult);
    },
    [fetchPage, filters.adult, showToast],
  );

  const onFiltersChange = useCallback(
    (next: Filters) => {
      const turningAdultOn = next.adult && !filters.adult;
      setFilters(next);
      // If the user flips the 18+ pill ON after fetching with adult=false,
      // re-query the backend so adult results are actually loaded.
      if (turningAdultOn && results.session && !results.fetchedAdult && !results.loading) {
        if (results.mode === "search" && results.query) {
          startSearch(results.query, true);
        } else if (results.mode === "browse" && results.cardIndex >= 0) {
          startBrowse(results.cardIndex, true);
        }
      }
    },
    [filters.adult, results, startSearch, startBrowse],
  );

  const returnHome = () => {
    activeSessionRef.current = "";
    fetchingRef.current = false;
    pageCacheRef.current.clear();
    setMaxKnownPage(0);
    setView("search");
    setResults(INITIAL_RESULTS);
    setFilters({ ...EMPTY_FILTERS, adult: settings?.adult_results ?? false });
    setQuery("");
  };

  const resultsRef = useRef(results);
  resultsRef.current = results;

  const goToPage = useCallback(
    (targetPage: number) => {
      const r = resultsRef.current;
      if (fetchingRef.current || r.loading || targetPage < 0) return;
      if (targetPage === r.page && !r.error) return;
      fetchPage(r, targetPage);
    },
    [fetchPage],
  );

  // Auto-retry once back online.
  useEffect(() => {
    if (online) {
      const r = resultsRef.current;
      if (r.error && !r.loading) {
        fetchPage(r, r.page);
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
    return [...list].sort((a, b) => compare(a, b, sort, sortAsc));
  }, [results.torrents, filters, sort, sortAsc, disabledSites]);

  const sortedSaved = useMemo(
    () => [...saved].sort((a, b) => compare(a, b, savedSort, savedSortAsc)),
    [saved, savedSort, savedSortAsc],
  );

  const onColumnSort = (next: SortOrder) => {
    if (next === sort) {
      setSortAsc((a) => !a);
    } else {
      setSort(next);
      setSortAsc(false);
    }
  };

  const onSavedColumnSort = (next: SortOrder) => {
    if (next === savedSort) {
      setSavedSortAsc((a) => !a);
    } else {
      setSavedSort(next);
      setSavedSortAsc(false);
    }
  };

  // ---- Magnet / save actions ----------------------------------------------------
  const savedIds = useMemo(() => new Set(saved.map((t) => t.id)), [saved]);

  const resolveMagnet = async (t: Torrent): Promise<string> => {
    if (t.magnet) return t.magnet;
    return api.fetchMagnet(t.page, t.site);
  };

  const onStartDownload = async (t: Torrent) => {
    if (resolvingId !== null) return;
    setResolvingId(t.id);
    try {
      const magnet = await resolveMagnet(t);
      setDownloadTarget({ torrent: t, magnet });
    } catch (e) {
      showToast(`Could not resolve magnet: ${e}`);
    } finally {
      setResolvingId(null);
    }
  };

  const onCopyMagnet = async (t: Torrent) => {
    if (copyingId !== null) return;
    setCopyingId(t.id);
    try {
      const magnet = await resolveMagnet(t);
      await api.copyText(magnet);
      showToast("Magnet link copied to clipboard");
    } catch (e) {
      showToast(`Could not copy magnet: ${e}`);
    } finally {
      setCopyingId(null);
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
        showToast("Removed from Vault");
      } else {
        setSaved(await api.addSaved(t));
        showToast("Stowed in Vault");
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
    return (
      <div className="app-loading">
        <img src={tortugaEmblem} alt="" className="loading-emblem" />
        <span>Entering Tortuga Harbor…</span>
      </div>
    );
  }

  const recent = settings.remember_searches ? settings.recent : [];
  const hasActiveResults =
    results.torrents.length > 0 || results.loading || results.error !== null;

  const searchBar = (
    <div className="search-row">
      <div className="search-box">
        <span className="search-leading-icon">
          <SearchIcon size={17} />
        </span>
        <input
          ref={searchInputRef}
          type="text"
          placeholder="Search movies, Linux ISOs, archives, music…"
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
        <div className="search-trailing">
          {query && (
            <button
              type="button"
              className="search-clear"
              title="Clear search"
              onMouseDown={(e) => {
                e.preventDefault();
                setQuery("");
                setSuggestions([]);
                setShowSuggestions(false);
                searchInputRef.current?.focus();
              }}
            >
              <CloseIcon size={14} />
            </button>
          )}
          <span className="kbd-hint" aria-hidden="true">
            <kbd>/</kbd>
          </span>
        </div>

        {showSuggestions && (
          <ul className="suggestions">
            {suggestions.map((s, i) => (
              <li
                key={s}
                className={i === suggIndex ? "selected" : ""}
                onMouseDown={() => startSearch(s)}
              >
                <SearchIcon size={13} className="sugg-icon" />
                <span>{s}</span>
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
                <span>Recent voyages</span>
                <button className="btn subtle" onMouseDown={clearRecent}>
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
        className="btn primary search-submit"
        onClick={() => startSearch(query)}
        disabled={results.loading || query.trim() === ""}
      >
        {results.loading ? <SpinnerIcon size={15} /> : "Search"}
      </button>
    </div>
  );

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <button
          type="button"
          className="brand"
          onClick={returnHome}
          title="Return to Tortuga Harbor"
        >
          <img src={tortugaEmblem} alt="Tortuga" className="brand-emblem" />
          <div className="brand-text">
            <span className="brand-name">TORTUGA</span>
            <span className="brand-tagline">FREE PORT</span>
          </div>
        </button>

        <nav className="sidebar-nav" aria-label="Main navigation">
          <button
            type="button"
            className={view === "search" ? "nav-item active" : "nav-item"}
            onClick={() => setView("search")}
          >
            <CompassIcon size={17} />
            <span className="nav-label">Harbor</span>
          </button>

          <button
            type="button"
            className={view === "saved" ? "nav-item active" : "nav-item"}
            onClick={() => setView("saved")}
          >
            <BookmarkIcon size={17} />
            <span className="nav-label">Vault</span>
            {saved.length > 0 && <span className="nav-badge">{saved.length}</span>}
          </button>

          <button
            type="button"
            className={view === "downloads" ? "nav-item active" : "nav-item"}
            onClick={() => setView("downloads")}
          >
            <AnchorIcon size={17} />
            <span className="nav-label">Cargo</span>
            {activeDownloads > 0 && (
              <span className="nav-badge live">{activeDownloads}</span>
            )}
          </button>

          <button
            type="button"
            className={view === "settings" ? "nav-item active" : "nav-item"}
            onClick={() => setView("settings")}
          >
            <HelmIcon size={17} />
            <span className="nav-label">Helm</span>
          </button>
        </nav>

        <div className="sidebar-footer">
          <div className={`status-pill ${online ? "online" : "offline"}`}>
            <span className="status-dot" />
            <span>{online ? "Open Sea" : "Offline"}</span>
          </div>
          <button
            type="button"
            className="theme-toggle"
            onClick={toggleQuickTheme}
            title={resolvedDark ? "Switch to sunlit vellum (Light)" : "Switch to midnight harbor (Dark)"}
          >
            {resolvedDark ? <SunIcon size={15} /> : <MoonIcon size={15} />}
          </button>
        </div>
      </aside>

      <div className="workspace">
        {!online && (
          <div className="banner offline">
            Becalmed — you are offline. Tortuga will resume searching as soon as connection returns.
          </div>
        )}

        {view === "search" && (
          <main className={hasActiveResults ? "main-content compact-mode" : "main-content hero-mode"}>
            {!hasActiveResults ? (
              <>
                <section
                  className="harbor-hero"
                  style={{ ["--hero-img" as string]: `url(${tortugaHarbor})` }}
                >
                  <div className="harbor-hero-scrim" />
                  <div className="harbor-hero-content">
                    <span className="harbor-eyebrow">
                      ÎLE DE LA TORTUE · 20°02′N 72°47′W
                    </span>
                    <h1 className="harbor-title">Chart the Open Seas</h1>
                    <p className="harbor-subtitle">
                      Search across every port at once — free, sovereign, and unlimited.
                    </p>
                    <div className="hero-search-wrap">{searchBar}</div>
                  </div>
                </section>

                <section className="discovery-section">
                  <div className="section-label-row">
                    <span className="section-kicker">Curated Currents</span>
                    <span className="section-hint">Browse the busiest routes right now</span>
                  </div>
                  <div className="browse-cards">
                    {BROWSE_CARDS.map((card, i) => (
                      <button
                        key={card.title}
                        type="button"
                        className="browse-card"
                        onClick={() => startBrowse(i)}
                      >
                        <span className="browse-icon">
                          <BrowseIcon icon={card.icon} size={18} />
                        </span>
                        <span className="browse-card-text">
                          <span className="browse-title">{card.title}</span>
                          <span className="browse-subtitle">{card.subtitle}</span>
                        </span>
                      </button>
                    ))}
                  </div>
                </section>
              </>
            ) : (
              <>
                <div
                  className="compact-harbor-bar"
                  style={{ ["--hero-img" as string]: `url(${tortugaHarbor})` }}
                >
                  <div className="compact-harbor-scrim" />
                  <div className="compact-harbor-inner">
                    {searchBar}
                    <div className="quick-browse-strip">
                      {BROWSE_CARDS.map((card, i) => (
                        <button
                          key={card.title}
                          type="button"
                          className={`quick-browse-pill ${
                            results.mode === "browse" && results.cardIndex === i ? "active" : ""
                          }`}
                          onClick={() => startBrowse(i)}
                        >
                          <BrowseIcon icon={card.icon} size={13} />
                          <span>{card.title}</span>
                        </button>
                      ))}
                      <button
                        type="button"
                        className="quick-browse-pill ghost"
                        onClick={returnHome}
                        title="Return to Harbor overview"
                      >
                        Harbor overview
                      </button>
                    </div>
                  </div>
                </div>

                {results.error && (
                  <div className="banner error">
                    <span>{results.error}</span>
                    <button
                      className="btn subtle"
                      onClick={() => fetchPage(results, results.page)}
                    >
                      Retry
                    </button>
                  </div>
                )}

                {(results.torrents.length > 0 || results.loading || results.page > 0) && (
                  <div className="results-section">
                    {results.torrents.length > 0 && (
                      <FilterPanel
                        filters={filters}
                        defaultAdult={settings.adult_results}
                        onChange={onFiltersChange}
                        sites={sites}
                        kinds={kinds}
                      />
                    )}
                    <div className="results-header">
                      <div className="results-summary">
                        <span className="results-title">
                          {results.mode === "search"
                            ? `“${results.query}”`
                            : BROWSE_CARDS[results.cardIndex].title}
                        </span>
                        <span className="results-meta">
                          {visible.length} {visible.length === 1 ? "result" : "results"}
                          {(results.hasMore || results.page > 0 || maxKnownPage > 0) &&
                            ` · page ${results.page + 1}`}
                          {" · sorted by "}
                          {SORT_NAMES[sort]}
                          {sortAsc ? " ▲" : ""}
                        </span>
                      </div>
                      {results.torrents.length > 0 && !results.loading && (
                        <button
                          type="button"
                          className={`peer-check-btn ${
                            checkingPeers
                              ? "checking"
                              : results.torrents.some((t) => t.live_checked)
                                ? "verified"
                                : ""
                          }`}
                          disabled={checkingPeers}
                          title="Query live UDP trackers (BEP 15) for real seed/leech counts"
                          onClick={() =>
                            verifyPagePeers(results.session, results.page, results.torrents, true)
                          }
                        >
                          {checkingPeers ? (
                            <>
                              <SpinnerIcon size={12} />
                              <span>Checking peers…</span>
                            </>
                          ) : results.torrents.some((t) => t.live_checked) ? (
                            <>
                              <span className="peer-dot" aria-hidden="true" />
                              <span>Live peers</span>
                            </>
                          ) : (
                            <span>Check peers</span>
                          )}
                        </button>
                      )}
                    </div>
                    <ResultsTable
                      torrents={visible}
                      sort={sort}
                      sortAsc={sortAsc}
                      onSort={onColumnSort}
                      onSave={onToggleSave}
                      onDownload={onStartDownload}
                      onCopyMagnet={onCopyMagnet}
                      resolvingId={resolvingId}
                      copyingId={copyingId}
                      isSaved={(t) => savedIds.has(t.id)}
                      loading={results.loading}
                      resetScrollKey={`${results.session}:${results.page}`}
                    />
                    {(results.page > 0 || results.hasMore || maxKnownPage > 0) && (
                      <nav className="pagination-bar" aria-label="Search results pagination">
                        <button
                          type="button"
                          className="btn page-nav-btn"
                          disabled={results.loading || results.page === 0}
                          onClick={() => goToPage(results.page - 1)}
                        >
                          ‹ Previous
                        </button>
                        <div className="page-numbers">
                          {Array.from(
                            { length: Math.max(maxKnownPage, results.page) + 1 },
                            (_, idx) => (
                              <button
                                key={idx}
                                type="button"
                                className={`page-num-btn ${results.page === idx ? "active" : ""}`}
                                aria-current={results.page === idx ? "page" : undefined}
                                disabled={results.loading}
                                onClick={() => goToPage(idx)}
                              >
                                {idx + 1}
                              </button>
                            ),
                          )}
                          {results.hasMore && (
                            <span className="page-ellipsis" aria-hidden="true">
                              …
                            </span>
                          )}
                        </div>
                        <button
                          type="button"
                          className="btn page-nav-btn"
                          disabled={results.loading || !results.hasMore}
                          onClick={() => goToPage(results.page + 1)}
                        >
                          {results.loading ? (
                            <>
                              <SpinnerIcon size={13} /> Loading…
                            </>
                          ) : (
                            "Next ›"
                          )}
                        </button>
                      </nav>
                    )}
                  </div>
                )}
              </>
            )}
          </main>
        )}

        {view === "saved" && (
          <main className="main-content">
            <div className="view-header">
              <div>
                <h2 className="view-title">The Vault</h2>
                <p className="view-subtitle">
                  {saved.length === 0
                    ? "Your bookmarked torrents, kept locally."
                    : `${saved.length} stowed ${saved.length === 1 ? "torrent" : "torrents"}`}
                </p>
              </div>
              {saved.length > 0 && (
                <div className="view-header-actions">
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
                        .then(() => showToast("All vaulted links copied"))
                    }
                  >
                    <CopyIcon size={14} /> Copy all links
                  </button>
                  <button
                    className="btn danger"
                    onClick={async () => {
                      for (const t of [...saved]) await onRemoveSaved(t);
                      showToast("Vault cleared");
                    }}
                  >
                    <TrashIcon size={14} /> Clear vault
                  </button>
                </div>
              )}
            </div>

            {saved.length === 0 ? (
              <div className="empty-state">
                <CompassRoseWatermark className="empty-compass" />
                <h3>Your vault is empty</h3>
                <p>
                  Bookmark any torrent from the Harbor to keep its magnet and details close at hand.
                </p>
                <button className="btn primary" onClick={() => setView("search")}>
                  Explore the Harbor
                </button>
              </div>
            ) : (
              <ResultsTable
                torrents={sortedSaved}
                sort={savedSort}
                sortAsc={savedSortAsc}
                onSort={onSavedColumnSort}
                onSave={onToggleSave}
                onDownload={onStartDownload}
                onCopyMagnet={onCopyMagnet}
                resolvingId={resolvingId}
                copyingId={copyingId}
                isSaved={() => true}
              />
            )}
          </main>
        )}

        {view === "downloads" && (
          <main className="main-content">
            <DownloadsView
              onToast={showToast}
              onActiveCountChange={setActiveDownloads}
              onExplore={() => setView("search")}
            />
          </main>
        )}

        {view === "settings" && (
          <main className="main-content">
            <SettingsPage
              settings={settings}
              onChange={updateSettings}
              emblemSrc={tortugaEmblem}
            />
          </main>
        )}
      </div>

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

      {toast && (
        <div className="toast" role="status" aria-live="polite">
          <span className="toast-dot" />
          {toast}
        </div>
      )}
    </div>
  );
}
