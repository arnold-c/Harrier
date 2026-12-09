// Zone priorities as rows to edit. Each row has three places, each a zone
// kind or blank; the all-sports row, the default for every sport, comes
// first and is always there.

import type { Sport, ZoneKind, ZonePriority } from "../api/bindings";
import { SPORT_LABELS } from "./format";

/** The order where no priority applies; as the backend's DEFAULT_ZONE_ORDER. */
export const DEFAULT_ZONE_ORDER: ZoneKind[] = ["power", "pace", "hr"];

export const PLACES = 3;

export type PriorityRow = { sport: Sport | null; sub_sport: string | null; kinds: (ZoneKind | "")[] };

function row(p: ZonePriority): PriorityRow {
  return { sport: p.sport, sub_sport: p.sub_sport, kinds: Array.from({ length: PLACES }, (_, i) => p.kinds[i] ?? "") };
}

/** Saved priorities as rows, the all-sports row first. */
export function priorityRows(saved: ZonePriority[]): PriorityRow[] {
  const all = saved.find((p) => p.sport === null) ?? { sport: null, sub_sport: null, kinds: DEFAULT_ZONE_ORDER };
  return [row(all), ...saved.filter((p) => p.sport !== null).map(row)];
}

/** A new row for a sport, in the default order. */
export function newRow(sport: Sport): PriorityRow {
  return row({ sport, sub_sport: null, kinds: DEFAULT_ZONE_ORDER });
}

/**
 * Rows as priorities, each kind once in its first place; an error message
 * when two rows are for the same sport and sub-sport.
 */
export function fromRows(rows: PriorityRow[]): ZonePriority[] | string {
  const seen = new Set<string>();
  const out: ZonePriority[] = [];
  for (const r of rows) {
    // A sub-sport only narrows a sport.
    const sub = r.sport && r.sub_sport?.trim() ? r.sub_sport.trim() : null;
    const key = `${r.sport ?? ""}|${sub ?? ""}`;
    if (seen.has(key)) {
      const name = r.sport ? SPORT_LABELS[r.sport] + (sub ? ` · ${sub}` : "") : "All sports";
      return `${name} has more than one row.`;
    }
    seen.add(key);
    const kinds = r.kinds.filter((k, i): k is ZoneKind => k !== "" && r.kinds.indexOf(k) === i);
    out.push({ sport: r.sport, sub_sport: sub, kinds });
  }
  return out;
}
