/** "12 h 34 m", "48 m", "Under a minute" */
export function formatPlaytime(seconds: number): string {
  if (seconds < 60) return "Under a minute";
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (hours === 0) return `${minutes} m`;
  if (minutes === 0) return `${hours} h`;
  return `${hours} h ${minutes} m`;
}

/** Elapsed time for a running game: 00:04:12 */
export function formatElapsed(seconds: number): string {
  const safe = Math.max(0, Math.floor(seconds));
  const h = Math.floor(safe / 3600);
  const m = Math.floor((safe % 3600) / 60);
  const s = safe % 60;
  const pad = (n: number) => n.toString().padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

/** Counts calendar days, so a game played last night was played "Yesterday". */
export function formatLastPlayed(unixSeconds: number, now = new Date()): string {
  const then = new Date(unixSeconds * 1000);
  const midnight = (date: Date) =>
    Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  const days = Math.round((midnight(now) - midnight(then)) / 86_400_000);
  if (days <= 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return `${days} days ago`;
  if (days < 14) return "Last week";
  if (days < 30) return `${Math.floor(days / 7)} weeks ago`;
  return then.toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

/** The line under a game's title: what is worth knowing before pressing Play. */
export function formatPlayed(
  playtimeS: number,
  lastPlayedAt: number | null,
  now = new Date(),
): string | null {
  if (lastPlayedAt === null) return null;
  const when = formatLastPlayed(lastPlayedAt, now);
  // Played before Galideck was there to count.
  if (playtimeS === 0) return `Played ${when.replace(/^(Today|Yesterday|Last)/, (word) => word.toLowerCase())}`;
  return `${formatPlaytime(playtimeS)}, ${when.replace(/^(Today|Yesterday|Last)/, (word) => word.toLowerCase())}`;
}

export function formatSize(bytes: number | null): string {
  if (bytes === null || bytes <= 0) return "Unknown size";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(value >= 10 || unit === 0 ? 0 : 1)} ${units[unit]}`;
}

export function initials(title: string): string {
  const words = title
    .replace(/[^\p{L}\p{N} ]/gu, " ")
    .split(/\s+/)
    .filter(Boolean);
  if (words.length === 0) return "?";
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (words[0][0] + words[1][0]).toUpperCase();
}
