/** Format a byte count (-1 → "—"). */
export function formatBytes(bytes: number): string {
  if (bytes < 0) return "—";
  if (bytes === 0) return "0 B";
  const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / Math.pow(1024, i);
  return `${value >= 10 || i === 0 ? Math.round(value) : value.toFixed(1)} ${units[i]}`;
}

/** Format an age in minutes as a human string (-1 → "—"). */
export function formatAge(minutes: number): string {
  if (minutes < 0) return "—";
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}h ago`;
  if (minutes < 10080) return `${Math.floor(minutes / 1440)}d ago`;
  if (minutes < 43200) return `${Math.floor(minutes / 10080)}w ago`;
  if (minutes < 525600) return `${Math.floor(minutes / 43200)}mo ago`;
  return `${Math.floor(minutes / 525600)}y ago`;
}

export function formatCount(n: number): string {
  if (n < 0) return "—";
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1000) return `${(n / 1000).toFixed(1)}k`;
  return String(n);
}