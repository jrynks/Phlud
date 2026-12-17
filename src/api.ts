import { invoke } from "@tauri-apps/api/core";
import type { DownloadInfo, NetworkFolder, SearchReply, Settings, Torrent } from "./types";

export const api = {
  newSession: () => invoke<string>("new_session"),

  search: (query: string, session: string, page: number, adult?: boolean) =>
    invoke<SearchReply>("search", { query, session, page, adult }),

  browse: (topList: number, session: string, page: number, adult?: boolean) =>
    invoke<SearchReply>("browse", { topList, session, page, adult }),

  suggestions: (query: string, hl?: string) =>
    invoke<string[]>("suggestions", { query, hl }),

  fetchMagnet: (page: string, site: string) =>
    invoke<string>("fetch_magnet", { page, site }),

  openUrl: (url: string) => invoke<void>("open_url", { url }),

  copyText: (text: string) => invoke<void>("copy_text", { text }),

  getSettings: () => invoke<Settings>("get_settings"),

  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),

  listSaved: () => invoke<Torrent[]>("list_saved"),

  addSaved: (torrent: Torrent) => invoke<Torrent[]>("add_saved", { torrent }),

  removeSaved: (id: string) => invoke<Torrent[]>("remove_saved", { id }),

  addRecent: (query: string) => invoke<string[]>("add_recent", { query }),

  clearRecent: () => invoke<string[]>("clear_recent"),

  startDownload: (magnet: string, outputFolder?: string | null) =>
    invoke<DownloadInfo>("start_download", { magnet, outputFolder: outputFolder ?? null }),

  listDownloads: () => invoke<DownloadInfo[]>("list_downloads"),

  pauseDownload: (id: number) => invoke<void>("pause_download", { id }),

  resumeDownload: (id: number) => invoke<void>("resume_download", { id }),

  removeDownload: (id: number, deleteFiles: boolean) =>
    invoke<void>("remove_download", { id, deleteFiles }),

  revealPath: (path: string) => invoke<void>("reveal_path", { path }),

  listNetworkFolders: () => invoke<NetworkFolder[]>("list_network_folders"),

  connectSmbShare: (url: string, username?: string, password?: string) =>
    invoke<string>("connect_smb_share", { url, username: username ?? null, password: password ?? null }),
};