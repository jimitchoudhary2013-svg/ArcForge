import type { StoreAsk, StoreItem, StoreNeed, StorePrice, ThisPc } from "./types.ts";

export const STORE_NAMES: Record<StoreItem["store"], string> = {
  steam: "Steam",
  epic: "Epic Games",
  gog: "GOG",
};

export function formatPrice({ cents, currency }: Pick<StorePrice, "cents" | "currency">): string {
  const amount = cents / 100;
  try {
    return new Intl.NumberFormat(undefined, {
      style: "currency",
      currency,
      minimumFractionDigits: Number.isInteger(amount) ? 0 : 2,
    }).format(amount);
  } catch {
    return `${amount} ${currency}`;
  }
}

/** "Ends in 5 h", counted down to what the store wrote. */
export function until(iso: string | null, now = Date.now()): string | null {
  if (!iso) return null;
  const left = Date.parse(iso) - now;
  if (Number.isNaN(left) || left <= 0) return null;
  const minutes = Math.ceil(left / 60_000);
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 48) return `${hours} h`;
  return `${Math.floor(hours / 24)} days`;
}

/** An offer that ran out while the list was still in the cache is not free any more. */
export function isOver(item: StoreItem, now = Date.now()): boolean {
  return item.endsAt !== null && Date.parse(item.endsAt) <= now;
}

export function hasStarted(item: StoreItem, now = Date.now()): boolean {
  return item.startsAt === null || Date.parse(item.startsAt) <= now;
}

export type Verdict = "fine" | "short" | "unknown";

export interface Check {
  what: string;
  needs: string;
  has: string | null;
  verdict: Verdict;
}

/** "8 GB RAM", "85 GB available space", "512 MB" */
export function gigabytes(text: string): number | null {
  const found = text.replace(",", ".").match(/(\d+(?:\.\d+)?)\s*(TB|GB|MB)/i);
  if (!found) return null;
  const amount = Number(found[1]);
  const unit = found[2].toUpperCase();
  return unit === "TB" ? amount * 1024 : unit === "MB" ? amount / 1024 : amount;
}

/**
 * Compares what can honestly be compared: memory and free space. Processor and
 * graphics names say nothing a program could rank, so they are only shown.
 */
export function compare(needs: StoreNeed[], pc: ThisPc | null): Check[] {
  return needs.map(({ what, value }) => {
    const plain = { what, needs: value, has: null, verdict: "unknown" as Verdict };
    const wanted = gigabytes(value);
    if (/memory|^ram/i.test(what) && !/video|graphics/i.test(what) && wanted && pc?.memoryGb) {
      const has = pc.memoryGb;
      // Windows keeps a little for itself, so 16 GB reads as 15.8.
      return { ...plain, has: `${Math.round(has)} GB`, verdict: has >= wanted * 0.93 ? "fine" : "short" };
    }
    if (/storage|hard d|disk/i.test(what) && wanted && pc?.freeGb) {
      return {
        ...plain,
        has: `${Math.floor(pc.freeGb)} GB free${pc.drive ? ` on ${pc.drive}` : ""}`,
        verdict: pc.freeGb >= wanted ? "fine" : "short",
      };
    }
    if (/processor|cpu/i.test(what) && pc?.processor) return { ...plain, has: pc.processor };
    return plain;
  });
}

export interface Genre {
  name: string;
  /** Steam's number for the tag. */
  id: number;
  /** Two hues to blend. */
  hues: [number, number];
}

export const GENRES: Genre[] = [
  { name: "Action", id: 19, hues: [345, 300] },
  { name: "Open world", id: 1695, hues: [165, 215] },
  { name: "Horror", id: 1667, hues: [355, 270] },
  { name: "RPG", id: 122, hues: [275, 320] },
  { name: "Shooter", id: 1774, hues: [22, 340] },
  { name: "Racing", id: 699, hues: [195, 255] },
  { name: "Co-op", id: 1685, hues: [310, 25] },
  { name: "Survival", id: 1662, hues: [140, 190] },
  { name: "Anime", id: 4085, hues: [325, 265] },
  { name: "Platformer", id: 1625, hues: [205, 285] },
  { name: "Puzzle", id: 1664, hues: [250, 185] },
  { name: "Strategy", id: 9, hues: [230, 290] },
  { name: "Simulation", id: 599, hues: [180, 240] },
  { name: "Sports", id: 701, hues: [15, 45] },
  { name: "Indie", id: 492, hues: [290, 340] },
];

export function sameAsk(a: StoreAsk, b: StoreAsk): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
