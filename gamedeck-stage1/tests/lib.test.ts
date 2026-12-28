import assert from "node:assert/strict";
import { test } from "node:test";
import { formatElapsed, formatLastPlayed, formatPlaytime } from "../src/lib/format.ts";
import { matchScore } from "../src/lib/search.ts";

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
  assert.ok(score("Hollow Knight", "hk") < Infinity);
  assert.ok(score("Hades", "co-op", ["co-op"]) < Infinity);
  assert.equal(score("Hades", "zelda"), Infinity);
  assert.ok(score("Portal", "por") < score("Super Portal", "por"));
  assert.ok(score("Super Portal", "por") < score("Import Tycoon", "por"));
});
