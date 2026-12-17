export interface Torrent {
  name: string;
  size: number; // bytes, -1 unknown
  seeders: number;
  leechers: number;
  age: number; // minutes, -1 unknown
  site: string;
  kind: string;
  page: string;
  magnet: string;
  verified: boolean;
  adult: boolean;
  id: string;
}

export interface NetworkFolder {
  label: string;
  path: string;
  kind: "mount" | "smb"; // mount = POSIX path; smb = mount on demand
}

export interface DownloadTag {
  name: string;
  folder: string; // empty = default download dir
}

export interface Settings {
  token: string;
  theme: "system" | "light" | "dark";
  text_size: number; // 0 normal, 1 large, 2 extra large
  adult_results: boolean;
  remember_searches: boolean;
  suggestions: boolean;
  sort: number; // SortOrder 0..4
  recent: string[];
  known_sites: string[];
  disabled_sites: string[];
  hidden_sites: string[]; // removed for good; never rediscovered
  download_dir: string; // empty = system Downloads folder
  download_tags: DownloadTag[];
}

export interface DownloadInfo {
  id: number;
  info_hash: string;
  name: string;
  state: "initializing" | "downloading" | "seeding" | "paused" | "error";
  paused: boolean;
  finished: boolean;
  progress: number; // 0.0 ..= 1.0
  downloaded_bytes: number;
  total_bytes: number;
  uploaded_bytes: number;
  download_bps: number;
  upload_bps: number;
  eta_seconds: number | null;
  output_folder: string;
  error: string | null;
}

export interface SearchReply {
  torrents: Torrent[];
  has_more: boolean;
}

export type SortOrder = 0 | 1 | 2 | 3 | 4;

export const SORT_NAMES = [
  "Most seeders",
  "Most leechers",
  "Newest",
  "Largest",
  "Smallest",
] as const;

export interface BrowseCard {
  topList: 0 | 1 | 2;
  title: string;
  subtitle: string;
  sort: SortOrder;
  icon: string;
}

export const BROWSE_CARDS: BrowseCard[] = [
  { topList: 0, title: "Today", subtitle: "The most seeded today", sort: 0, icon: "🔥" },
  { topList: 1, title: "This week", subtitle: "The most seeded this week", sort: 0, icon: "📈" },
  { topList: 2, title: "This month", subtitle: "The most seeded this month", sort: 0, icon: "📅" },
  { topList: 0, title: "Newest", subtitle: "The newest of the last 24 hours", sort: 2, icon: "🕐" },
];