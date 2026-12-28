/** Lowercase, strip punctuation, collapse spaces — mirrors the Rust sort key. */
function normalize(value: string): string {
  return value
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

/**
 * Returns a score for how well `query` matches `text`, or null for no match.
 * Lower is better. A direct prefix beats a word-start beats an abbreviation, so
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

  const skipped = initialsScore(haystack, needle.replaceAll(" ", ""));
  return skipped === null ? null : 100 + skipped;
}

/**
 * Matches the way people abbreviate: letters follow each other, or jump to the
 * start of a later word. "hk" and "hokni" find "Hollow Knight"; "lo" does not
 * find "Marble Kingdom". Returns how many words were jumped over.
 */
function initialsScore(haystack: string, needle: string): number | null {
  const dead = new Set<string>();

  const from = (at: number, letter: number): number | null => {
    if (letter === needle.length) return 0;
    if (dead.has(`${at},${letter}`)) return null;
    if (letter > 0 && haystack[at] === needle[letter]) {
      const straight = from(at + 1, letter + 1);
      if (straight !== null) return straight;
    }
    let jumps = 0;
    for (let word = nextWord(haystack, at, letter === 0); word !== -1; word = nextWord(haystack, word + 1, false)) {
      if (haystack[word] === needle[letter]) {
        const rest = from(word + 1, letter + 1);
        if (rest !== null) return jumps + rest + 1;
      }
      jumps += 1;
    }
    dead.add(`${at},${letter}`);
    return null;
  };

  return from(0, 0);
}

function nextWord(text: string, at: number, hereCounts: boolean): number {
  if (hereCounts) return at;
  const space = text.indexOf(" ", at);
  return space === -1 ? -1 : space + 1;
}

/** Matches a game on its title or any of its tags, taking the better score. */
export function matchScore(title: string, tags: string[], query: string): number | null {
  const scores = [fuzzyScore(title, query), ...tags.map((tag) => fuzzyScore(tag, query))]
    .filter((score): score is number => score !== null);
  return scores.length ? Math.min(...scores) : null;
}
