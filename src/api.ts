import { invoke } from "@tauri-apps/api/core";
import type { DownloadInfo, NetworkFolder, PeerStats, SearchReply, Settings, Torrent } from "./types";

const isTauri = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const DEFAULT_BROWSER_SETTINGS: Settings = {
  token: "",
  theme: "dark",
  text_size: 0,
  adult_results: false,
  remember_searches: true,
  suggestions: true,
  sort: 0,
  recent: [],
  known_sites: [],
  disabled_sites: [],
  hidden_sites: [],
  download_dir: "",
  download_tags: [],
  minimize_to_tray: true,
};

export const api = {
  newSession: () =>
    isTauri() ? invoke<string>("new_session") : Promise.resolve("browser-preview"),

  search: (query: string, session: string, page: number, adult?: boolean) =>
    invoke<SearchReply>("search", { query, session, page, adult }),

  browse: (topList: number, session: string, page: number, adult?: boolean) =>
    invoke<SearchReply>("browse", { topList, session, page, adult }),

  suggestions: (query: string, hl?: string) =>
    isTauri() ? invoke<string[]>("suggestions", { query, hl }) : Promise.resolve([]),

  fetchMagnet: (page: string, site: string) =>
    invoke<string>("fetch_magnet", { page, site }),

  checkPeers: (hashes: string[], force?: boolean): Promise<Record<string, PeerStats>> =>
    isTauri()
      ? invoke<Record<string, PeerStats>>("check_peers", { hashes, force: force ?? false })
      : Promise.resolve({} as Record<string, PeerStats>),

  openUrl: (url: string) => invoke<void>("open_url", { url }),

  copyText: (text: string) =>
    isTauri()
      ? invoke<void>("copy_text", { text })
      : navigator.clipboard.writeText(text),

  getSettings: () =>
    isTauri()
      ? invoke<Settings>("get_settings")
      : Promise.resolve({ ...DEFAULT_BROWSER_SETTINGS }),

  setSettings: (settings: Settings) =>
    isTauri() ? invoke<void>("set_settings", { settings }) : Promise.resolve(),

  listSaved: () =>
    isTauri() ? invoke<Torrent[]>("list_saved") : Promise.resolve([]),

  addSaved: (torrent: Torrent) => invoke<Torrent[]>("add_saved", { torrent }),

  removeSaved: (id: string) => invoke<Torrent[]>("remove_saved", { id }),

  addRecent: (query: string) => invoke<string[]>("add_recent", { query }),

  clearRecent: () => invoke<string[]>("clear_recent"),

  startDownload: (magnet: string, outputFolder?: string | null, name?: string | null) =>
    invoke<DownloadInfo>("start_download", {
      magnet,
      outputFolder: outputFolder ?? null,
      name: name ?? null,
    }),

  listDownloads: () =>
    isTauri() ? invoke<DownloadInfo[]>("list_downloads") : Promise.resolve([]),

  pauseDownload: (id: number) => invoke<void>("pause_download", { id }),

  resumeDownload: (id: number) => invoke<void>("resume_download", { id }),

  removeDownload: (id: number, deleteFiles: boolean) =>
    invoke<void>("remove_download", { id, deleteFiles }),

  revealPath: (path: string) => invoke<void>("reveal_path", { path }),

  listNetworkFolders: () =>
    isTauri() ? invoke<NetworkFolder[]>("list_network_folders") : Promise.resolve([]),

  connectSmbShare: (url: string, username?: string, password?: string) =>
    invoke<string>("connect_smb_share", {
      url,
      username: username ?? null,
      password: password ?? null,
    }),
};
