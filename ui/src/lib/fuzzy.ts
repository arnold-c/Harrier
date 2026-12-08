// Fuzzy matching for suggestions such as workout codes. Every word of the
// query must be found in the text, in any order; within a word, letters may
// be skipped ("5x10 z4" and "5x10z4" both find "5x10min Z4 efforts").
// Whole-word and word-start matches rank first, then shorter texts.

/** True where a new word or number starts in `text`. */
function wordStart(text: string, i: number): boolean {
  if (i === 0) return true;
  const [a, b] = [text[i - 1], text[i]];
  return /[\s\-_/.,:;()+]/.test(a) || /\d/.test(a) !== /\d/.test(b);
}

/** How well one lower-case word matches lower-case `text`; null when it does not. */
function wordScore(word: string, text: string): number | null {
  const at = text.indexOf(word);
  if (at >= 0) return 100 + 2 * word.length + (wordStart(text, at) ? 20 : 0) - 0.1 * at;
  // Letters in order: runs of adjacent letters and word starts score more,
  // and long skips less.
  let score = 0;
  let run = 0;
  let prev = -2;
  for (const ch of word) {
    const i = text.indexOf(ch, prev + 1);
    if (i < 0) return null;
    run = i === prev + 1 ? run + 1 : 0;
    score += 1 + 2 * run + (wordStart(text, i) ? 3 : 0) - 0.2 * Math.min(i - prev - 1, 5);
    prev = i;
  }
  return score;
}

/** How well `query` matches `text`, higher is better; null when it does not. */
export function fuzzyScore(query: string, text: string): number | null {
  const haystack = text.toLowerCase();
  let total = 0;
  for (const word of query.toLowerCase().split(/\s+/).filter(Boolean)) {
    const s = wordScore(word, haystack);
    if (s === null) return null;
    total += s;
  }
  return total - 0.01 * text.length;
}

/**
 * The best `limit` matches for `query`, best first. A blank query keeps the
 * items' own order, so callers can list the most used first.
 */
export function fuzzyFilter(query: string, items: string[], limit = 8): string[] {
  if (!query.trim()) return items.slice(0, limit);
  return items
    .map((item, i) => ({ item, i, score: fuzzyScore(query, item) }))
    .filter((m): m is { item: string; i: number; score: number } => m.score !== null)
    .sort((a, b) => b.score - a.score || a.i - b.i)
    .slice(0, limit)
    .map((m) => m.item);
}
