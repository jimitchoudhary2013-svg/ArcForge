import type { GameView, StoreAsk, StoreItem } from "./types";

/** Where the user is. */
export type Place =
  | { kind: "home" }
  | { kind: "library" }
  | { kind: "game"; id: number }
  | { kind: "discover" }
  | { kind: "browse"; title: string; ask: StoreAsk }
  | { kind: "store"; item: StoreItem }
  | { kind: "downloads" }
  | { kind: "clips" }
  | { kind: "friends" }
  | { kind: "streaming" }
  | { kind: "settings" }
  | { kind: "account" };

/** Which part of the library is shown. */
export type View =
  | { kind: "library" }
  | { kind: "favorites" }
  | { kind: "recent" }
  | { kind: "launcher"; id: string }
  | { kind: "own" }
  | { kind: "away" }
  | { kind: "hidden" };

export type SortKey = "lastPlayed" | "title" | "playtime" | "size" | "added";

/** Favourites are an ordinary tag, so they need no place of their own to live. */
const FAVORITE = "favorite";
const RECENT_DAYS = 30;

export function isFavorite(game: GameView): boolean {
  return game.tags.some((tag) => tag.toLowerCase() === FAVORITE);
}

/** The tags people typed themselves. */
export function ownTags(game: GameView): string[] {
  return game.tags.filter((tag) => tag.toLowerCase() !== FAVORITE);
}

export function withFavorite(tags: string[], favorite: boolean): string[] {
  const others = tags.filter((tag) => tag.toLowerCase() !== FAVORITE);
  return favorite ? [...others, FAVORITE] : others;
}

export function isFromLauncher(game: GameView): boolean {
  return game.source !== "manual" && game.source !== "scan";
}

/**
 * A launcher's game that is not on this PC any more. A game added by hand whose
 * file is missing stays in view instead, because only the user can fix that.
 */
export function isAway(game: GameView): boolean {
  return isFromLauncher(game) && !game.ready && game.installPath === null;
}

export function isInView(game: GameView, view: View, now = Date.now() / 1000): boolean {
  if (view.kind === "hidden") return game.hidden;
  if (game.hidden) return false;
  if (view.kind === "away") return isAway(game);
  if (isAway(game)) return false;
  switch (view.kind) {
    case "library":
      return true;
    case "favorites":
      return isFavorite(game);
    case "recent":
      return game.lastPlayedAt !== null && now - game.lastPlayedAt < RECENT_DAYS * 86_400;
    case "launcher":
      return game.source === view.id;
    case "own":
      return !isFromLauncher(game);
    default:
      return false;
  }
}

export function sortGames(games: GameView[], sort: SortKey): GameView[] {
  const byTitle = (a: GameView, b: GameView) => a.sortTitle.localeCompare(b.sortTitle);
  const most = (value: (game: GameView) => number) => (a: GameView, b: GameView) =>
    value(b) - value(a) || byTitle(a, b);
  const order = {
    title: byTitle,
    lastPlayed: most((game) => game.lastPlayedAt ?? 0),
    playtime: most((game) => game.playtimeS),
    size: most((game) => game.installSize ?? 0),
    added: most((game) => game.addedAt),
  }[sort];
  return [...games].sort(order);
}

/** The game the banner is about: what is running, or else what was played last. */
export function bannerGame(
  games: GameView[],
  running: Record<number, { startedAt: number }>,
): GameView | null {
  const visible = games.filter((game) => !game.hidden && !isAway(game));
  const playing = visible
    .filter((game) => running[game.id])
    .sort((a, b) => running[b.id].startedAt - running[a.id].startedAt);
  const played = visible
    .filter((game) => game.lastPlayedAt !== null && game.ready)
    .sort((a, b) => (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0));
  return playing[0] ?? played[0] ?? null;
}

/** In the library, installed, and never once started. */
export function neverPlayed(games: GameView[]): GameView[] {
  return games
    .filter((game) => !game.hidden && game.ready && game.lastPlayedAt === null)
    .sort((a, b) => b.addedAt - a.addedAt || a.sortTitle.localeCompare(b.sortTitle));
}

/** Liked enough to play for a while, but not for a month. Most played first. */
export function missed(games: GameView[], now = Date.now() / 1000): GameView[] {
  return games
    .filter(
      (game) =>
        !game.hidden &&
        game.ready &&
        game.lastPlayedAt !== null &&
        now - game.lastPlayedAt >= RECENT_DAYS * 86_400,
    )
    .sort((a, b) => b.playtimeS - a.playtimeS || a.sortTitle.localeCompare(b.sortTitle));
}
