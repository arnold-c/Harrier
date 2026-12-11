// Pure helpers for season / block / phase hierarchy, reordering, cycle prevention,
// and sibling overlap detection (used by SeasonPane and SeasonGanttModal).

import type { Season } from "../api/bindings";
import { parseDate } from "./format";

export interface SeasonRow {
  season: Season;
  depth: number;
  siblingIndex: number;
  siblingCount: number;
  overlaps: { withName: string; days: number; from: string; to: string }[];
}

function cmpSeason(a: Season, b: Season): number {
  const oa = a.sort_order ?? 0;
  const ob = b.sort_order ?? 0;
  if (oa !== ob) return oa - ob;
  if (a.start_date !== b.start_date) return a.start_date < b.start_date ? -1 : 1;
  return (a.id ?? 0) - (b.id ?? 0);
}

/** Returns all descendant IDs of `rootId` (used to prevent reparenting cycles). */
export function descendantIds(seasons: Season[], rootId: number): Set<number> {
  const out = new Set<number>();
  const stack = [rootId];
  while (stack.length > 0) {
    const cur = stack.pop()!;
    for (const s of seasons) {
      if (s.parent_id === cur && s.id !== null && !out.has(s.id)) {
        out.add(s.id);
        stack.push(s.id);
      }
    }
  }
  return out;
}

/** Whether `targetParentId` is a legal parent for `seasonId` (not self or descendant). */
export function canReparent(seasons: Season[], seasonId: number, targetParentId: number | null): boolean {
  if (targetParentId === null) return true;
  if (seasonId === targetParentId) return false;
  return !descendantIds(seasons, seasonId).has(targetParentId);
}

/** Inclusive day overlap between two YYYY-MM-DD spans, or null if disjoint. */
export function dateOverlap(
  aStart: string,
  aEnd: string,
  bStart: string,
  bEnd: string,
): { from: string; to: string; days: number } | null {
  const from = aStart > bStart ? aStart : bStart;
  const to = aEnd < bEnd ? aEnd : bEnd;
  if (from > to) return null;
  const ms = parseDate(to).getTime() - parseDate(from).getTime();
  const days = Math.round(ms / 86_400_000) + 1;
  return { from, to, days };
}

export interface SeasonTreeOptions {
  /** Reverse sibling order at every level of the tree (e.g. newest season at the top). */
  reverse?: boolean;
}

/** Flattens seasons into pre-order tree rows with sibling order and overlap diagnostics. */
export function flattenSeasonTree(seasons: Season[], options?: SeasonTreeOptions): SeasonRow[] {
  const reverse = options?.reverse === true;
  const byId = new Set(seasons.map((s) => s.id).filter((id): id is number => id !== null));
  const childrenOf = (parentId: number | null): Season[] => {
    const list = seasons
      .filter((s) => {
        // Treat orphaned parent_ids (pointing outside the list) as top-level.
        const pid = s.parent_id !== null && byId.has(s.parent_id) ? s.parent_id : null;
        return pid === parentId;
      })
      .sort(cmpSeason);
    return reverse ? list.reverse() : list;
  };

  const rows: SeasonRow[] = [];
  const visited = new Set<number>();

  const walk = (parentId: number | null, depth: number) => {
    const sibs = childrenOf(parentId);
    for (let i = 0; i < sibs.length; i++) {
      const s = sibs[i];
      if (s.id !== null) {
        if (visited.has(s.id)) continue;
        visited.add(s.id);
      }
      const overlaps: SeasonRow["overlaps"] = [];
      for (let j = 0; j < sibs.length; j++) {
        if (i === j) continue;
        const other = sibs[j];
        const ov = dateOverlap(s.start_date, s.end_date, other.start_date, other.end_date);
        if (ov) {
          overlaps.push({ withName: other.name, ...ov });
        }
      }
      rows.push({
        season: s,
        depth,
        siblingIndex: i,
        siblingCount: sibs.length,
        overlaps,
      });
      if (s.id !== null) walk(s.id, depth + 1);
    }
  };

  walk(null, 0);
  return rows;
}

/**
 * Computes updated `sort_order` values for a sibling group after moving `seasonId`
 * by `delta` (`-1` up, `+1` down) in the current display order. Returns only the
 * rows that need to be persisted.
 */
export function reorderSibling(
  seasons: Season[],
  seasonId: number,
  delta: -1 | 1,
  options?: SeasonTreeOptions,
): Season[] {
  const target = seasons.find((s) => s.id === seasonId);
  if (!target) return [];
  const sibs = seasons
    .filter((s) => s.parent_id === target.parent_id)
    .sort(cmpSeason);
  const idx = sibs.findIndex((s) => s.id === seasonId);
  const canonicalDelta = options?.reverse ? -delta : delta;
  const swapIdx = idx + canonicalDelta;
  if (idx < 0 || swapIdx < 0 || swapIdx >= sibs.length) return [];

  const next = [...sibs];
  const [moved] = next.splice(idx, 1);
  next.splice(swapIdx, 0, moved);

  return next.map((s, i) => ({ ...s, sort_order: (i + 1) * 10 }));
}

/**
 * Returns the season `delta` places from `currentId` in display order
 * (`flattenSeasonTree`), or null when there are no seasons or stepping past
 * either end. When no season is currently selected (`currentId` is null or not
 * found), stepping forward selects the first season and stepping backward
 * selects the last.
 */
export function stepSeason(rows: SeasonRow[], currentId: number | null, delta: -1 | 1): Season | null {
  const navigable = rows.filter((r) => r.season.id !== null);
  if (navigable.length === 0) return null;
  const idx = currentId === null ? -1 : navigable.findIndex((r) => r.season.id === currentId);
  if (idx < 0) return (delta > 0 ? navigable[0] : navigable[navigable.length - 1]).season;
  return navigable[idx + delta]?.season ?? null;
}
