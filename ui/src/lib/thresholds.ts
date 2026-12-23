// Threshold kinds with their display units and input conversion, and the
// threshold in effect for a sport and date.

import type { Sport, Threshold, ThresholdKind, ZoneKind, ZoneSet } from "../api/bindings";
import type { Units } from "./format";
import { PACE_UNITS } from "./pace";
import type { PaceUnit } from "./pace";

/**
 * Thresholds measured on an activity, offered for saving together (from
 * the same date and source, so they stay linked): an AeT test's heart rate
 * with the power and pace at it, or an AnT test's.
 */
export type ThresholdProposal = {
  title: string;
  detail: string;
  values: { kind: ThresholdKind; value: number }[];
  sport: Sport;
  sub_sport: string | null;
  date: string;
  /** Such as "aet_test:12" for activity 12. */
  source: string;
};

export const THRESHOLD_KINDS: { kind: ThresholdKind; label: string }[] = [
  { kind: "ftp", label: "FTP" },
  { kind: "cp", label: "Critical power" },
  { kind: "w_prime", label: "W′" },
  { kind: "lthr", label: "LTHR" },
  { kind: "max_hr", label: "Max HR" },
  { kind: "rest_hr", label: "Resting HR" },
  { kind: "threshold_pace", label: "Threshold pace" },
  { kind: "aet_hr", label: "AeT heart rate" },
  { kind: "aet_power", label: "AeT power" },
  { kind: "aet_pace", label: "AeT pace" },
];

/** Thresholds stored as a speed and typed as a pace. */
const isPace = (kind: ThresholdKind) => kind === "threshold_pace" || kind === "aet_pace";

/** A pace threshold's unit: `pace` when given (the sport's), else per km or mile. */
const paceOf = (units: Units, pace?: PaceUnit): PaceUnit => pace ?? (units === "imperial" ? "mi" : "km");

/** The unit a threshold is typed in; a pace in `pace`, the sport's (see `sportPaceUnit`). */
export function inputUnit(kind: ThresholdKind, units: Units, pace?: PaceUnit): string {
  switch (kind) {
    case "ftp":
    case "cp":
    case "aet_power":
      return "W";
    case "w_prime":
      return "kJ";
    case "threshold_pace":
    case "aet_pace":
      return PACE_UNITS[paceOf(units, pace)].label;
    default:
      return "bpm";
  }
}

/** Stored value (W, J, bpm, m/s) as typed text. */
export function toInput(kind: ThresholdKind, value: number, units: Units, pace?: PaceUnit): string {
  if (kind === "w_prime") return (value / 1000).toFixed(1);
  if (isPace(kind)) {
    const secs = Math.round(PACE_UNITS[paceOf(units, pace)].metres / value);
    return `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
  }
  return String(Math.round(value));
}

/** Typed text to the stored value; `null` when it cannot be read. */
export function fromInput(kind: ThresholdKind, text: string, units: Units, pace?: PaceUnit): number | null {
  const t = text.trim();
  if (isPace(kind)) {
    const m = /^(\d+):(\d{1,2})$/.exec(t);
    const secs = m ? Number(m[1]) * 60 + Number(m[2]) : Number(t) * 60;
    return Number.isFinite(secs) && secs > 0 ? PACE_UNITS[paceOf(units, pace)].metres / secs : null;
  }
  const v = Number(t.replace(",", "."));
  if (!Number.isFinite(v) || v <= 0) return null;
  return kind === "w_prime" ? v * 1000 : v;
}

/** How well a threshold's sport fits: 2 for sport and sub-sport, 1 for the sport, 0 for all sports. */
function specificity(t: Threshold, sport: Sport | null, sub: string | null): number | null {
  if (t.sport === null) return 0;
  if (t.sport !== sport) return null;
  if (t.sub_sport === null) return 1;
  return t.sub_sport === sub ? 2 : null;
}

/**
 * The threshold of `kind` in effect on `date` for a sport (`null` for every
 * sport) and sub-sport, picked as the backend does: the most specific, then
 * the latest.
 */
export function thresholdInEffect(list: Threshold[], kind: ThresholdKind, sport: Sport | null, sub: string | null, date: string): Threshold | null {
  let best: { t: Threshold; spec: number } | null = null;
  for (const t of list) {
    const spec = t.kind === kind && t.valid_from <= date ? specificity(t, sport, sub) : null;
    if (spec === null) continue;
    if (!best || spec > best.spec || (spec === best.spec && t.valid_from > best.t.valid_from)) best = { t, spec };
  }
  return best?.t ?? null;
}

export type SourceKind = "fit" | "gc" | "manual";

export const SOURCE_LABELS: Record<SourceKind, string> = {
  fit: "Fit",
  gc: "GC",
  manual: "Manual",
};

export const SOURCE_COLOURS: Record<SourceKind, string> = {
  fit: "#59a14f",
  gc: "#4e79a7",
  manual: "#e15759",
};

const SOURCE_RANK: Record<SourceKind, number> = {
  fit: 0,
  gc: 1,
  manual: 2,
};

/** Classifies a threshold or zone-set `source` string into Fit, GC, or Manual. */
export function classifySource(source: string): SourceKind {
  if (source.startsWith("goldencheetah")) return "gc";
  if (
    source.startsWith("cp_fit:") ||
    source.startsWith("aet_test:") ||
    source.startsWith("ant_test:")
  ) {
    return "fit";
  }
  return "manual";
}

export const THRESHOLD_COLUMN_ORDER: ThresholdKind[] = [
  "cp",
  "w_prime",
  "ftp",
  "aet_power",
  "lthr",
  "max_hr",
  "rest_hr",
  "aet_hr",
  "threshold_pace",
  "aet_pace",
];

export const THRESHOLD_SHORT_LABELS: Record<ThresholdKind, string> = {
  cp: "CP",
  w_prime: "W′",
  ftp: "FTP",
  aet_power: "AeT Power",
  lthr: "LTHR",
  max_hr: "Max HR",
  rest_hr: "Rest HR",
  aet_hr: "AeT HR",
  threshold_pace: "Thresh. Pace",
  aet_pace: "AeT Pace",
};

export interface ThresholdDateRow {
  key: string;
  valid_from: string;
  sourceKind: SourceKind;
  rawSources: string[];
  cells: Partial<Record<ThresholdKind, Threshold>>;
  items: Threshold[];
}

export interface ThresholdSportTable {
  key: string;
  sport: Sport | null;
  sub_sport: string | null;
  columns: ThresholdKind[];
  rows: ThresholdDateRow[];
}

function compareSportScope(
  a: { sport: Sport | null; sub_sport: string | null },
  b: { sport: Sport | null; sub_sport: string | null },
): number {
  if (a.sport === null && b.sport !== null) return -1;
  if (a.sport !== null && b.sport === null) return 1;
  if (a.sport !== b.sport) return (a.sport ?? "").localeCompare(b.sport ?? "");
  if (a.sub_sport === null && b.sub_sport !== null) return -1;
  if (a.sub_sport !== null && b.sub_sport === null) return 1;
  return (a.sub_sport ?? "").localeCompare(b.sub_sport ?? "");
}

/**
 * Groups single-value thresholds into per-sport tables. Within each sport,
 * entries are grouped by `(valid_from, sourceKind)` so values imported or
 * created together share a row while competing sources on the same date split
 * across separate rows for side-by-side comparison.
 */
export function groupThresholdsBySport(thresholds: Threshold[]): ThresholdSportTable[] {
  const bySport = new Map<string, { sport: Sport | null; sub_sport: string | null; items: Threshold[] }>();
  for (const t of thresholds) {
    const key = `${t.sport ?? "all"}|${t.sub_sport ?? ""}`;
    const bucket = bySport.get(key);
    if (bucket) bucket.items.push(t);
    else bySport.set(key, { sport: t.sport, sub_sport: t.sub_sport, items: [t] });
  }

  return [...bySport.entries()]
    .sort(([, a], [, b]) => compareSportScope(a, b))
    .map(([key, bucket]) => {
      const presentKinds = new Set<ThresholdKind>(bucket.items.map((t) => t.kind));
      const columns = THRESHOLD_COLUMN_ORDER.filter((k) => presentKinds.has(k));

      const byRow = new Map<string, ThresholdDateRow>();
      // Sort ascending by id so if duplicates of the same (date, sourceKind, kind) exist,
      // the latest id wins in `cells` while every record is kept in `items`.
      const ordered = [...bucket.items].sort((a, b) => (a.id ?? 0) - (b.id ?? 0));
      for (const t of ordered) {
        const sourceKind = classifySource(t.source);
        const rowKey = `${t.valid_from}|${sourceKind}`;
        let row = byRow.get(rowKey);
        if (!row) {
          row = {
            key: rowKey,
            valid_from: t.valid_from,
            sourceKind,
            rawSources: [],
            cells: {},
            items: [],
          };
          byRow.set(rowKey, row);
        }
        if (t.source && !row.rawSources.includes(t.source)) row.rawSources.push(t.source);
        row.cells[t.kind] = t;
        row.items.push(t);
      }

      const rows = [...byRow.values()].sort(
        (a, b) =>
          b.valid_from.localeCompare(a.valid_from) ||
          SOURCE_RANK[a.sourceKind] - SOURCE_RANK[b.sourceKind],
      );

      return {
        key,
        sport: bucket.sport,
        sub_sport: bucket.sub_sport,
        columns,
        rows,
      };
    });
}

export const ZONE_KIND_ORDER: { kind: ZoneKind; label: string }[] = [
  { kind: "hr", label: "Heart rate" },
  { kind: "power", label: "Power" },
  { kind: "pace", label: "Pace" },
];

export interface ZoneSportTable {
  key: string;
  kind: ZoneKind;
  sport: Sport | null;
  sub_sport: string | null;
  maxZones: number;
  rows: { set: ZoneSet; sourceKind: SourceKind }[];
}

export interface ZoneKindSection {
  kind: ZoneKind;
  label: string;
  tables: ZoneSportTable[];
}

/**
 * Groups zone sets first by zone kind (Heart rate / Power / Pace), then by
 * sport/sub-sport, with each sport table listing rows newest-date-first and
 * carrying the maximum zone column count for Z1..ZN headers.
 */
export function groupZoneSetsByKindAndSport(sets: ZoneSet[]): ZoneKindSection[] {
  const sections: ZoneKindSection[] = [];
  for (const { kind, label } of ZONE_KIND_ORDER) {
    const ofKind = sets.filter((z) => z.kind === kind);
    if (ofKind.length === 0) continue;

    const bySport = new Map<string, { sport: Sport | null; sub_sport: string | null; items: ZoneSet[] }>();
    for (const z of ofKind) {
      const key = `${kind}|${z.sport ?? "all"}|${z.sub_sport ?? ""}`;
      const bucket = bySport.get(key);
      if (bucket) bucket.items.push(z);
      else bySport.set(key, { sport: z.sport, sub_sport: z.sub_sport, items: [z] });
    }

    const tables: ZoneSportTable[] = [...bySport.entries()]
      .sort(([, a], [, b]) => compareSportScope(a, b))
      .map(([key, bucket]) => {
        const rows = bucket.items
          .map((set) => ({ set, sourceKind: classifySource(set.source) }))
          .sort(
            (a, b) =>
              b.set.valid_from.localeCompare(a.set.valid_from) ||
              SOURCE_RANK[a.sourceKind] - SOURCE_RANK[b.sourceKind] ||
              (b.set.id ?? 0) - (a.set.id ?? 0),
          );
        const maxZones = Math.max(0, ...rows.map((r) => Math.max(r.set.bounds.length, r.set.names.length)));
        return {
          key,
          kind,
          sport: bucket.sport,
          sub_sport: bucket.sub_sport,
          maxZones,
          rows,
        };
      });

    sections.push({ kind, label, tables });
  }
  return sections;
}

