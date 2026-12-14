// How imported activities match library ones, in words: the merge they
// call for (stack recordings of one session, extend with one that
// continues it), the streams compared, how far they differ, the metadata
// in conflict, whether a match is close enough for a tolerance, and the
// review list's filters on all that.

import type { ImportMatch, MatchStream, MatchVerdict, StagedActivity } from "../api/client";

export const STREAMS: MatchStream[] = ["hr", "speed", "power", "cadence", "alt", "position"];

export const STREAM_LABELS: Record<MatchStream, string> = {
  hr: "HR",
  speed: "speed",
  power: "power",
  cadence: "cadence",
  alt: "altitude",
  position: "GPS",
};

/** Metadata by edit key, as conflicts and additions name them. */
const FIELD_LABELS: Record<string, string> = {
  name: "title",
  sport: "sport",
  rpe: "RPE",
  weight: "weight",
  workout_zone: "workout zone",
  workout_code: "workout code",
  keywords: "keywords",
  notes: "notes",
  is_test: "test effort",
};

export const fieldLabel = (key: string): string => FIELD_LABELS[key] ?? key;

/** A percentage with enough digits to tell small differences apart. */
export function pct(value: number): string {
  return `${value < 0.1 && value > 0 ? value.toFixed(2) : value.toFixed(1)} %`;
}

/** The largest stream difference, if any stream was compared. */
export function worstPct(m: ImportMatch): number | null {
  return m.streams.length ? Math.max(...m.streams.map((s) => s.diff_pct)) : null;
}

/**
 * Whether a match is close enough at `tolerancePct` for every stream: the
 * same session, streams compared, no metadata in conflict, and adding no
 * more than `timeToleranceS` of time.
 */
export function within(m: ImportMatch | null, tolerancePct: number, timeToleranceS: number): boolean {
  return (
    m !== null &&
    m.kind === "same" &&
    m.streams.length > 0 &&
    m.conflicts.length === 0 &&
    m.extends_s <= timeToleranceS &&
    m.streams.every((s) => s.diff_pct <= tolerancePct)
  );
}

const minutes = (s: number) => (s < 90 ? `${Math.round(s)} s` : `${Math.round(s / 60)} min`);

/** The stream differences, such as "HR 0.0 %, speed 0.07 %". */
export function streamText(m: ImportMatch, tolerances?: MatchVerdict["tolerances"]): string {
  return m.streams
    .map((s) => {
      const tol = tolerances?.[s.stream];
      return `${STREAM_LABELS[s.stream]} ${pct(s.diff_pct)}${tol === undefined ? "" : ` (≤ ${pct(tol)})`}`;
    })
    .join(", ");
}

/** The merge a match calls for: stack one session's recordings, or extend with one that continues it. */
export type MergeKind = "stack" | "extend";

export const MERGE_KIND_LABELS: Record<MergeKind, string> = { stack: "Stack", extend: "Extend" };

export function mergeKind(m: ImportMatch): MergeKind {
  return m.kind === "same" ? "stack" : "extend";
}

/** A match in a line, as the review list shows it beside its merge kind. */
export function describeMatch(m: ImportMatch): string {
  if (m.kind === "continues") return "continues it, one after the other";
  const parts = [m.streams.length ? `differs by ${streamText(m)}` : "no streams in common to compare"];
  if (m.extends_s > 0) parts.push(`runs ${minutes(m.extends_s)} longer`);
  if (m.conflicts.length) parts.push(`${m.conflicts.map(fieldLabel).join(", ")} ${m.conflicts.length === 1 ? "differs" : "differ"}`);
  return `same session, ${parts.join("; ")}`;
}

/** The review list's filters; each narrows the others. */
export type ReviewFilters = {
  /**
   * Every activity, those matching a library one, those matching none, or
   * library activities a duplicate scan moved to the list.
   */
  show: "all" | "compare" | "new" | "duplicates";
  /** Any merge kind, or only matches that stack or extend. */
  kind: "all" | MergeKind;
  /**
   * Off, or only matches within `tolerancePct` on every stream (see
   * `within`), or only matches that are not. Activities with no match have
   * no difference to measure, so either leaves them out.
   */
  closeness: "off" | "within" | "outside";
  tolerancePct: number;
  timeToleranceS: number;
};

export const NO_FILTERS: ReviewFilters = { show: "all", kind: "all", closeness: "off", tolerancePct: 1, timeToleranceS: 60 };

/** Whether a staged activity passes the review list's filters. */
export function passes(s: StagedActivity, f: ReviewFilters): boolean {
  const m = s.matched;
  const matches = s.likely_duplicate !== null;
  return (
    (f.show === "all" || (f.show === "duplicates" ? s.from_library : matches === (f.show === "compare"))) &&
    (f.kind === "all" || (m !== null && mergeKind(m) === f.kind)) &&
    (f.closeness === "off" || (m !== null && within(m, f.tolerancePct, f.timeToleranceS) === (f.closeness === "within")))
  );
}

/** Why a file matched, for the ignore list: the measurements, tolerances and what it added. */
export function describeVerdict(v: MatchVerdict): string {
  const measured = `${streamText(v.measured, v.tolerances)}, times within ${v.time_tolerance_s} s`;
  const added = v.added.length ? `added ${v.added.map(fieldLabel).join(", ")}` : "added nothing";
  return `${measured}; ${added}`;
}
