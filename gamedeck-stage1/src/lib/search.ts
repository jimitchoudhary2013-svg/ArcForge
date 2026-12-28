/** Lowercase, strip punctuation, collapse spaces — mirrors the Rust sort key. */
function normalize(value: string): string {
  return value
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

/**
 * Returns a score for how well `query` matches `text`, or null for no match.
 * Lower is better. A direct prefix beats a word-start beats a subsequence, so
 * typing "hk" finds "Hollow Knight" but exact names still sort first.
 */
export function fuzzyScore(text: string, query: string): number | null {
  const haystack = normalize(text);
  const needle = normalize(query);
  if (!needle) return 0;
  if (!haystack) return null;

  if (haystack.startsWith(needle)) return 0;

  const index = haystack.indexOf(needle);
  if (index === 0) return 0;
  if (index > 0) {
    // A match at the start of any word is worth more than one mid-word.
    const atWordStart = haystack[index - 1] === " ";
    return atWordStart ? 10 + index : 40 + index;
  }

  // Subsequence: every character of the query appears in order.
  let position = 0;
  let gaps = 0;
  for (const char of needle) {
    if (char === " ") continue;
    const found = haystack.indexOf(char, position);
    if (found === -1) return null;
    gaps += found - position;
    position = found + 1;
  }
  return 100 + gaps;
}

/** Matches a game on its title or any of its tags, taking the better score. */
export function matchScore(title: string, tags: string[], query: string): number | null {
  const scores = [fuzzyScore(title, query), ...tags.map((tag) => fuzzyScore(tag, query))]
    .filter((score): score is number => score !== null);
  return scores.length ? Math.min(...scores) : null;
}
