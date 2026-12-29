import assert from "node:assert/strict";
import { test } from "node:test";
import { formatElapsed, formatLastPlayed, formatPlaytime } from "../src/lib/format.ts";
import { formatPlayed } from "../src/lib/format.ts";
import { contrast, mainColour, tint } from "../src/lib/colour.ts";
import type { Colour } from "../src/lib/colour.ts";
import { matchScore } from "../src/lib/search.ts";
import { usernameProblem } from "../src/lib/account.ts";
import type { GameView } from "../src/lib/types.ts";
import { compare, formatPrice, gigabytes, hasStarted, isOver, until } from "../src/lib/store.ts";
import type { StoreItem } from "../src/lib/types.ts";
import {
  bannerGame,
  isInView,
  missed,
  neverPlayed,
  ownTags,
  sortGames,
  withFavorite,
} from "../src/lib/views.ts";

test("playtime never shows sixty minutes", () => {
  assert.equal(formatPlaytime(7199), "1 h 59 m");
  assert.equal(formatPlaytime(7200), "2 h");
  assert.equal(formatPlaytime(59), "Under a minute");
});

test("elapsed time grows an hours column", () => {
  assert.equal(formatElapsed(65), "01:05");
  assert.equal(formatElapsed(3725), "1:02:05");
  assert.equal(formatElapsed(-3), "00:00");
});

test("last played counts calendar days, not 24-hour blocks", () => {
  const now = new Date(2026, 11, 28, 9, 0);
  const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime() / 1000;
  assert.equal(formatLastPlayed(at(28, 1), now), "Today");
  assert.equal(formatLastPlayed(at(27, 23), now), "Yesterday");
  assert.equal(formatLastPlayed(at(25, 12), now), "3 days ago");
  assert.equal(formatLastPlayed(at(20, 12), now), "Last week");
  assert.equal(formatLastPlayed(at(10, 12), now), "2 weeks ago");
});

test("search finds initials and tags, and ranks exact starts first", () => {
  const score = (title: string, query: string, tags: string[] = []) =>
    matchScore(title, tags, query) ?? Infinity;
  for (const query of ["hk", "hokn", "holkni", "knight", "low"]) {
    assert.ok(score("Hollow Knight", query) < Infinity, query);
  }
  assert.ok(score("The Witcher 3: Wild Hunt", "tw3") < Infinity);
  assert.ok(score("Grand Theft Auto V", "gtav") < Infinity);
  assert.ok(score("Counter-Strike 2", "cs2") < Infinity);
  assert.equal(score("Marble Kingdom", "lo"), Infinity);
  assert.equal(score("Little Lighthouse", "lo"), Infinity);
  assert.equal(score("Hollow Knight", "hnt"), Infinity);
  assert.ok(score("Hades", "co-op", ["co-op"]) < Infinity);
  assert.equal(score("Hades", "zelda"), Infinity);
  assert.ok(score("Portal", "por") < score("Super Portal", "por"));
  assert.ok(score("Super Portal", "por") < score("Import Tycoon", "por"));
});

test("a cover's main colour is read from its file name", () => {
  assert.deepEqual(mainColour("C:\\covers\\0123456789ab0123456789ab-ff8000.jpg"), [255, 128, 0]);
  assert.equal(mainColour("C:\\covers\\picture.jpg"), null);
  assert.equal(mainColour(null), null);
});

test("the Play button's label is readable on every colour", () => {
  const parse = (css: string) => css.match(/\d+/g)!.map(Number) as Colour;
  for (let step = 0; step < 512; step += 1) {
    const colour = [(step % 8) * 36, ((step >> 3) % 8) * 36, (step >> 6) * 36] as Colour;
    const { background, color } = tint(colour);
    const ratio = contrast(parse(background), parse(color));
    assert.ok(ratio >= 4.5, `${colour} gives ${background} at ${ratio.toFixed(2)}`);
  }
});

const DAY = 86_400;
const game = (id: number, over: Partial<GameView> = {}): GameView =>
  ({
    id,
    title: `Game ${id}`,
    sortTitle: `game ${id}`,
    source: "steam",
    installPath: "C:\\g",
    hidden: false,
    ready: true,
    tags: [],
    lastPlayedAt: null,
    playtimeS: 0,
    installSize: null,
    addedAt: id,
    ...over,
  }) as GameView;

test("each view shows the games it is named after", () => {
  const now = 1_000 * DAY;
  const games = [
    game(1, { tags: ["Favorite", "co-op"], lastPlayedAt: now - DAY }),
    game(2, { source: "epic", lastPlayedAt: now - 90 * DAY }),
    game(3, { ready: false, installPath: null }),
    game(4, { source: "manual", ready: false }),
    game(5, { hidden: true }),
  ];
  const ids = (view: Parameters<typeof isInView>[1]) =>
    games.filter((entry) => isInView(entry, view, now)).map((entry) => entry.id);
  assert.deepEqual(ids({ kind: "library" }), [1, 2, 4], "a missing file stays visible");
  assert.deepEqual(ids({ kind: "favorites" }), [1]);
  assert.deepEqual(ids({ kind: "recent" }), [1]);
  assert.deepEqual(ids({ kind: "launcher", id: "epic" }), [2]);
  assert.deepEqual(ids({ kind: "own" }), [4]);
  assert.deepEqual(ids({ kind: "away" }), [3]);
  assert.deepEqual(ids({ kind: "hidden" }), [5]);
});

test("favourites are kept apart from the tags people typed", () => {
  assert.deepEqual(ownTags(game(1, { tags: ["co-op", "favorite"] })), ["co-op"]);
  assert.deepEqual(withFavorite(["co-op"], true), ["co-op", "favorite"]);
  assert.deepEqual(withFavorite(["co-op", "Favorite"], false), ["co-op"]);
});

test("the banner prefers what is running over what was played last", () => {
  const games = [game(1, { lastPlayedAt: 50 }), game(2, { lastPlayedAt: 90 }), game(3)];
  assert.equal(bannerGame(games, {})?.id, 2);
  assert.equal(bannerGame(games, { 3: { startedAt: 1 } })?.id, 3);
  assert.equal(bannerGame([game(1, { lastPlayedAt: 50, ready: false })], {}), null);
  assert.equal(bannerGame([game(1)], {}), null);
});

test("sorting never changes the list it was given", () => {
  const games = [game(1, { installSize: 5 }), game(2, { installSize: 9 })];
  assert.deepEqual(sortGames(games, "size").map((entry) => entry.id), [2, 1]);
  assert.deepEqual(sortGames(games, "added").map((entry) => entry.id), [2, 1]);
  assert.deepEqual(games.map((entry) => entry.id), [1, 2]);
});

test("time played before Galideck is not made up", () => {
  const now = new Date(2026, 11, 28, 9);
  const yesterday = new Date(2026, 11, 27, 20).getTime() / 1000;
  assert.equal(formatPlayed(0, null, now), null);
  assert.equal(formatPlayed(0, yesterday, now), "Played yesterday");
  assert.equal(formatPlayed(5400, yesterday, now), "1 h 30 m, yesterday");
});

const offer = (more: Partial<StoreItem>): StoreItem => ({
  store: "epic", id: "1", title: "Sample", wide: [], tall: [], price: null, free: true,
  about: null, startsAt: null, endsAt: null, url: "", ...more,
});

test("a giveaway counts down and is gone when it is over", () => {
  const now = Date.parse("2026-12-28T12:00:00Z");
  assert.equal(until("2026-12-28T16:30:00Z", now), "4 h");
  assert.equal(until("2026-12-28T12:20:00Z", now), "20 min");
  assert.equal(until("2027-01-02T12:00:00Z", now), "5 days");
  assert.equal(until("2026-12-28T11:00:00Z", now), null);
  assert.equal(until("nonsense", now), null);
  assert.ok(isOver(offer({ endsAt: "2026-12-28T11:59:00Z" }), now));
  assert.ok(!isOver(offer({ endsAt: null }), now));
  assert.ok(!hasStarted(offer({ startsAt: "2026-12-28T16:00:00Z" }), now));
});

test("prices keep the store's currency", () => {
  assert.match(formatPrice({ cents: 129900, currency: "INR" }), /1,?299/);
  assert.match(formatPrice({ cents: 1799, currency: "EUR" }), /17[.,]99/);
});

test("a PC is only judged on what can be compared", () => {
  assert.equal(gigabytes("512 MB"), 0.5);
  assert.equal(gigabytes("1 TB available space"), 1024);
  assert.equal(gigabytes("Any"), null);
  const needs = [
    { what: "Memory", value: "16 GB RAM" },
    { what: "Storage", value: "85 GB available space" },
    { what: "Graphics", value: "GTX 1060 with 6 GB of memory" },
    { what: "Processor", value: "Core i5" },
  ];
  const pc = { memoryGb: 15.8, freeGb: 40, drive: "C:", processor: "Core i7" };
  assert.deepEqual(
    compare(needs, pc).map((check) => check.verdict),
    ["fine", "short", "unknown", "unknown"],
  );
  // Nothing is claimed about a PC that could not be looked at.
  assert.ok(compare(needs, null).every((check) => check.verdict === "unknown" && !check.has));
});

test("home only suggests games that are really here", () => {
  const now = 2_000_000_000;
  const all = [
    { id: 1, ready: true, lastPlayedAt: null, addedAt: 5, sortTitle: "a" },
    { id: 2, ready: false, lastPlayedAt: null, addedAt: 9, sortTitle: "b" },
    { id: 3, ready: true, hidden: true, lastPlayedAt: null, addedAt: 9, sortTitle: "c" },
    { id: 4, ready: true, lastPlayedAt: now - 40 * 86_400, playtimeS: 10, sortTitle: "d" },
    { id: 5, ready: true, lastPlayedAt: now - 90 * 86_400, playtimeS: 99, sortTitle: "e" },
    { id: 6, ready: true, lastPlayedAt: now - 60, playtimeS: 999, sortTitle: "f" },
  ] as unknown as GameView[];
  assert.deepEqual(neverPlayed(all).map((game) => game.id), [1]);
  assert.deepEqual(missed(all, now).map((game) => game.id), [5, 4]);
});

test("usernames follow the server's rules", () => {
  assert.equal(usernameProblem("jim_01"), null);
  assert.equal(usernameProblem("Jim"), null);
  assert.match(usernameProblem("ab") ?? "", /at least 3/);
  assert.match(usernameProblem("a".repeat(21)) ?? "", /20/);
  assert.match(usernameProblem("jim choudhary") ?? "", /letters/);
  assert.match(usernameProblem("jürgen") ?? "", /letters/);
});
