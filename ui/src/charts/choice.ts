// Choosing laps and segments in the lists of the plots, the map and the
// laps table. The choice is shared (`ctx.chosen`), so every list shows it
// and any can clear it; its span is the selection the plots zoom to and
// the map frames.

import { clickSelect } from "../lib/selection";
import type { Selection } from "../lib/selection";
import { rangeToX } from "./laps";
import type { ChartContext, ChosenRange } from "./types";

/**
 * The keys chosen after clicking `key` in the ordered list `keys`, with the
 * usual modifiers; a plain click on the only item chosen unchooses it.
 */
export function clickChoice(
  sel: Selection,
  keys: string[],
  key: string,
  e: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean },
): Selection {
  const plain = !e.shiftKey && !e.metaKey && !e.ctrlKey;
  if (plain && sel.chosen.length === 1 && sel.chosen[0] === key) return { chosen: [], anchor: null };
  return clickSelect(sel, keys, key, { shift: e.shiftKey, additive: e.metaKey || e.ctrlKey });
}

/** The span of some chosen items in seconds, or null for none. */
export function chosenSpan(items: readonly ChosenRange[]): { start_s: number; end_s: number } | null {
  if (items.length === 0) return null;
  return { start_s: Math.min(...items.map((i) => i.start_s)), end_s: Math.max(...items.map((i) => i.end_s)) };
}

/** What some chosen items are called together: "Lap 3", or "Lap 2 – Lap 4". */
export function chosenLabel(items: readonly ChosenRange[]): string | null {
  if (items.length === 0) return null;
  const sorted = [...items].sort((a, b) => a.start_s - b.start_s);
  return sorted.length === 1 ? sorted[0].label : `${sorted[0].label} – ${sorted[sorted.length - 1].label}`;
}

/** Chooses `items` for every page: selects their span and zooms to it; none clears both. */
export function applyChoice(ctx: ChartContext, items: ChosenRange[], distance: ArrayLike<number> | null): void {
  const span = chosenSpan(items);
  const range = span ? rangeToX(span, ctx.xAxis, distance) : null;
  if (ctx.choose) ctx.choose(items, range);
  else ctx.setSelection(range);
}

/**
 * Applies a click on `key` among `rows` (this list's items, in order),
 * keeping items chosen in other lists when the click adds to them.
 */
export function chooseByClick(
  ctx: ChartContext,
  current: readonly ChosenRange[],
  anchor: string | null,
  rows: readonly ChosenRange[],
  key: string,
  e: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean },
  distance: ArrayLike<number> | null,
): string | null {
  const next = clickChoice({ chosen: current.map((c) => c.key), anchor }, rows.map((r) => r.key), key, e);
  const byKey = new Map([...current, ...rows].map((r) => [r.key, r]));
  applyChoice(
    ctx,
    next.chosen.flatMap((k) => {
      const r = byKey.get(k);
      return r ? [{ key: r.key, label: r.label, start_s: r.start_s, end_s: r.end_s }] : [];
    }),
    distance,
  );
  return next.anchor;
}
