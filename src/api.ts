import { invoke } from "@tauri-apps/api/core";
import type { SearchReply, Settings, Torrent } from "./types";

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
};