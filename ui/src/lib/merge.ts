// Merge labels and plan edits. In the import review, activities to merge
// are labelled with a group letter and a position, "A1", "A2", "B1", … so
// several merges can be set up in one session. For Combine, position 1 is
// the base (name, sport, laps); for Join, positions give the order. The UI
// calls Combine "Stack" (it deepens an activity) and Join "Extend" (it
// lengthens one).

import type {
  Activity,
  Alignment,
  Bounds,
  LapRule,
  LapSource,
  MergeFieldChoice,
  MergeFieldProposal,
  MergeMode,
  MergePlan,
  MergeSources,
  MergeStream,
  PartLaps,
} from "../api/bindings";
import { duration } from "./format";

export type MergeLabel = { group: string; order: number | null };
export type MergeGroup = { group: string; ids: number[] };

/** "a2" → { group: "A", order: 2 }; "B" → { group: "B", order: null }; else null. */
export function parseLabel(text: string): MergeLabel | null {
  const m = /^\s*([A-Za-z]{1,3})\s*(\d{1,3})?\s*$/.exec(text);
  return m ? { group: m[1].toUpperCase(), order: m[2] ? Number(m[2]) : null } : null;
}

/** A label tidied for display: " a2 " → "A2"; unreadable text is kept. */
export function tidyLabel(text: string): string {
  const l = parseLabel(text);
  return l ? `${l.group}${l.order ?? ""}` : text.trim();
}

/**
 * Groups of two or more labelled activities, by letter. Each group lists
 * its activities by position, then unnumbered ones in `order`.
 */
export function mergeGroups(labels: Record<number, string>, order: number[]): MergeGroup[] {
  const byGroup = new Map<string, { id: number; order: number | null; index: number }[]>();
  order.forEach((id, index) => {
    const l = parseLabel(labels[id] ?? "");
    if (!l) return;
    byGroup.set(l.group, [...(byGroup.get(l.group) ?? []), { id, order: l.order, index }]);
  });
  const rank = (o: number | null) => o ?? Number.POSITIVE_INFINITY;
  return [...byGroup.entries()]
    .filter(([, members]) => members.length >= 2)
    .sort(([a], [b]) => a.length - b.length || a.localeCompare(b))
    .map(([group, members]) => ({
      group,
      ids: [...members].sort((a, b) => rank(a.order) - rank(b.order) || a.index - b.index).map((m) => m.id),
    }));
}

/** Problems worth showing: a label used twice, a group of one, unreadable text. */
export function labelProblems(labels: Record<number, string>): string[] {
  const parsed = Object.values(labels)
    .filter((t) => t.trim())
    .map((t) => [t, parseLabel(t)] as const);
  const problems: string[] = parsed.filter(([, l]) => !l).map(([t]) => `“${t.trim()}” is not a label like A1`);
  const seen = new Map<string, number>();
  const groups = new Map<string, number>();
  for (const [, l] of parsed) {
    if (!l) continue;
    groups.set(l.group, (groups.get(l.group) ?? 0) + 1);
    if (l.order !== null) seen.set(`${l.group}${l.order}`, (seen.get(`${l.group}${l.order}`) ?? 0) + 1);
  }
  for (const [label, n] of seen) if (n > 1) problems.push(`${label} is used ${n} times`);
  for (const [group, n] of groups) if (n === 1) problems.push(`${group} has only one activity`);
  return problems;
}

/** Group letters in order: A … Z, AA, AB, … */
function letters(i: number): string {
  return i < 26 ? String.fromCharCode(65 + i) : letters(Math.floor(i / 26) - 1) + letters(i % 26);
}

/** The first group letter no label uses. */
export function nextGroup(labels: Record<number, string>): string {
  const used = new Set(Object.values(labels).map((t) => parseLabel(t)?.group));
  let i = 0;
  while (used.has(letters(i))) i++;
  return letters(i);
}

/** Labels `ids` as the next free group, numbered in the order given. */
export function labelAsGroup(labels: Record<number, string>, ids: number[]): Record<number, string> {
  const group = nextGroup(labels);
  return { ...labels, ...Object.fromEntries(ids.map((id, i) => [id, `${group}${i + 1}`])) };
}

function span(a: Activity): [number, number] {
  const start = new Date(a.start_utc).getTime() / 1000;
  return [start, start + a.duration_s];
}

/** Recordings further apart than this are not suggested as one session. */
export const SESSION_GAP_S = 15 * 60;

/**
 * Labels unlabelled activities that look like one session as merge
 * groups: the same sport, each overlapping the one before or starting
 * within {@link SESSION_GAP_S} of its end. Numbered in time order.
 */
export function suggestGroups(activities: Activity[], labels: Record<number, string>): Record<number, string> {
  const free = byStart(activities.filter((a) => !parseLabel(labels[a.id] ?? "")));
  const sessions: Activity[][] = [];
  for (const a of free) {
    const open = sessions.find((s) => {
      const last = s[s.length - 1];
      return last.sport === a.sport && span(a)[0] <= Math.max(...s.map((x) => span(x)[1])) + SESSION_GAP_S;
    });
    if (open) open.push(a);
    else sessions.push([a]);
  }
  return sessions
    .filter((s) => s.length > 1)
    .reduce(
      (out, s) =>
        labelAsGroup(
          out,
          s.map((a) => a.id),
        ),
      labels,
    );
}

/** What committing a merge does with its parts, saved as this setting. */
export const MERGE_SOURCES_SETTING = "merge_sources";
/** Whether deleting a merged activity deletes its hidden parts (else puts them back), saved as this setting. */
export const MERGE_DELETE_PARTS_SETTING = "merge_delete_parts";

/** The saved choice of what a merge does with its parts: hide them unless set otherwise. */
export function parseMergeSources(v: unknown): MergeSources {
  return v === "keep" || v === "delete" ? v : "hide";
}

/**
 * What a merge does with its parts: as saved, but a duplicate pair is
 * never kept as copies (`noCopies`), which would count it twice.
 */
export function mergeSourcesFor(saved: MergeSources, noCopies: boolean): MergeSources {
  return noCopies && saved === "keep" ? "hide" : saved;
}

/** What the UI calls each choice of what a merge does with its parts. */
export const MERGE_SOURCES_LABELS: Record<MergeSources, string> = {
  hide: "Hide them, so the merge can be undone",
  keep: "Keep library activities as copies",
  delete: "Delete them",
};

/** What the UI calls each mode. */
export const MODE_LABELS: Record<MergeMode, string> = {
  combine: "Stack streams",
  join: "Extend one after another",
};

/** Combine when any two recordings overlap in time, else Join. */
export function guessMode(activities: Activity[]): MergeMode {
  const spans = activities.map(span);
  const overlap = spans.some(([s1, e1], i) => spans.some(([s2, e2], j) => i < j && s1 < e2 && s2 < e1));
  return overlap ? "combine" : "join";
}

/** Activities sorted by start time. */
export function byStart<T extends { start_utc: string }>(activities: T[]): T[] {
  return [...activities].sort((a, b) => new Date(a.start_utc).getTime() - new Date(b.start_utc).getTime());
}

const CHANNEL_NAMES: Record<string, string> = {
  power: "power",
  hr: "heart rate",
  cadence: "cadence",
  speed: "speed",
  alt: "altitude",
};

/** How a part was placed, in words. */
export function alignmentText(a: Alignment): string {
  switch (a.by) {
    case "first":
      return "first part";
    case "clock":
      return "by start time";
    case "streams":
      return `matched on ${a.keys.map((k) => CHANNEL_NAMES[k] ?? k).join(", ")} (r = ${a.score.toFixed(2)})`;
    case "sequence":
      return "straight after the part before";
    case "unaligned":
      return "placed at the start: nothing matched; check it";
    case "manual":
      return "moved by hand";
  }
}

/**
 * Where a Stack's streams come from, in words: "all from X", or how many
 * from each part in plan order. A stream not chosen comes from the first
 * part that has it.
 */
export function streamSourcesText(plan: MergePlan, streams: MergeStream[], label: (id: number) => string): string {
  const sources = streams.map((s) => plan.sources[String(s.key)] ?? s.parts[0]);
  const counts = plan.parts
    .map((p) => ({ id: p.activity, count: sources.filter((id) => id === p.activity).length }))
    .filter((c) => c.count > 0);
  if (counts.length === 1) return `all from ${label(counts[0].id)}`;
  return counts.map((c) => `${c.count} from ${label(c.id)}`).join(", ");
}

/**
 * A Stack's stream sources with every stream part `id` has taken from it;
 * streams it lacks keep their source.
 */
export function streamsFrom(sources: MergePlan["sources"], streams: MergeStream[], id: number): MergePlan["sources"] {
  const taken = streams.filter((s) => s.parts.includes(id)).map((s) => [String(s.key), id] as const);
  return { ...sources, ...Object.fromEntries(taken) };
}

/** Whether every stream part `id` has, and some other part has too, is taken from it. */
export function allStreamsFrom(plan: MergePlan, streams: MergeStream[], id: number): boolean {
  return streams
    .filter((s) => s.parts.length > 1 && s.parts.includes(id))
    .every((s) => (plan.sources[String(s.key)] ?? s.parts[0]) === id);
}

/** A Stack's span in seconds, from the earliest part's start to the latest part's end. */
export function mergedSpan(plan: MergePlan, lengths: number[]): number {
  if (plan.parts.length === 0) return 0;
  const start = Math.min(...plan.parts.map((p) => p.offset_s));
  return Math.max(...plan.parts.map((p, i) => p.offset_s + (lengths[i] ?? 0))) - start;
}

/** The box around every one of `all`, or null with none. */
export function unionBounds(all: (Bounds | null | undefined)[]): Bounds | null {
  const some = all.filter((b): b is Bounds => !!b);
  if (some.length === 0) return null;
  return {
    min_lat: Math.min(...some.map((b) => b.min_lat)),
    min_lon: Math.min(...some.map((b) => b.min_lon)),
    max_lat: Math.max(...some.map((b) => b.max_lat)),
    max_lon: Math.max(...some.map((b) => b.max_lon)),
  };
}

/**
 * An x axis `extent` widened to run from 0 to at least `end`, so pages
 * of different lengths share one axis; as it is without an end.
 */
export function pinnedDomain(extent: [number, number], end: number | null | undefined): [number, number] {
  if (!end || !extent.every(Number.isFinite)) return extent;
  return [Math.min(extent[0], 0), Math.max(extent[1], end)];
}

/** The seconds of an Extend preview that part `id` fills, from the preview's start. */
export function partStretch(plan: MergePlan, lengths: number[], id: number): [number, number] | null {
  const i = plan.parts.findIndex((p) => p.activity === id);
  if (i < 0) return null;
  const start = plan.parts[i].offset_s - Math.min(...plan.parts.map((p) => p.offset_s));
  return [start, start + (lengths[i] ?? 0)];
}

/** Seconds from the first part's start to each part's start. */
export function relativeOffsets(plan: MergePlan): number[] {
  const first = plan.parts[0]?.offset_s ?? 0;
  return plan.parts.map((p) => p.offset_s - first);
}

/** Moves one part to start `offset` seconds after the first part's start. */
export function setRelativeOffset(plan: MergePlan, index: number, offset: number): MergePlan {
  const first = plan.parts[0].offset_s;
  return {
    ...plan,
    parts: plan.parts.map((p, i) => (i === index ? { ...p, offset_s: first + Math.round(offset), alignment: { by: "manual" } } : p)),
  };
}

/** In a Join, the seconds between each part and the one before (0 for the first). */
export function joinGaps(plan: MergePlan, lengths: number[]): number[] {
  return plan.parts.map((p, i) => (i === 0 ? 0 : p.offset_s - (plan.parts[i - 1].offset_s + lengths[i - 1])));
}

/** Sets the gap before one part of a Join; the parts after it move with it. */
export function setJoinGap(plan: MergePlan, lengths: number[], index: number, gap: number): MergePlan {
  const delta = Math.max(0, Math.round(gap)) - joinGaps(plan, lengths)[index];
  return {
    ...plan,
    parts: plan.parts.map((p, i) =>
      i < index ? p : { ...p, offset_s: p.offset_s + delta, alignment: i === index ? { by: "manual" } : p.alignment },
    ),
  };
}

/**
 * Means over `buckets` even slices of the seconds `from` to `to`, where
 * sample `i` of `values` falls at second `i + shift`; null where nothing
 * was recorded. Draws a recording placed in a merge.
 */
export function traceMeans(values: ArrayLike<number>, shift: number, from: number, to: number, buckets: number): (number | null)[] {
  const width = (to - from) / buckets;
  return Array.from({ length: buckets }, (_, b) => {
    const lo = Math.max(0, Math.ceil(from + b * width - shift));
    const hi = Math.min(values.length, Math.ceil(from + (b + 1) * width - shift));
    let sum = 0;
    let n = 0;
    for (let i = lo; i < hi; i++) {
      if (Number.isFinite(values[i])) {
        sum += values[i];
        n++;
      }
    }
    return n ? sum / n : null;
  });
}

/** A lap rule as its device would put it: "1 km", "1 mi", "400 m", "5:00". */
export function lapRuleText(rule: LapRule): string {
  if (rule.by === "time") return duration(rule.seconds);
  const miles = rule.metres / 1609.344;
  if (Math.abs(miles - Math.round(miles)) < 1e-3) return `${Math.round(miles)} mi`;
  return rule.metres >= 1000 && rule.metres % 1000 === 0 ? `${rule.metres / 1000} km` : `${Math.round(rule.metres)} m`;
}

/** Identifies a lap source, to tell choices apart. */
export function lapKey(source: LapSource): string {
  switch (source.kind) {
    case "regular":
      return source.rule.by === "time" ? `time:${source.rule.seconds}` : `distance:${source.rule.metres}`;
    case "part":
      return `part:${source.activity}`;
    case "each":
      return "each";
  }
}

export type LapOption = { key: string; source: LapSource; label: string };

/**
 * The lap choices of a merge: rebuilding by each regular rule the parts
 * follow; for Combine, one part's laps; for Join, each part's own.
 */
export function lapOptions(mode: MergeMode, activities: Activity[], laps: PartLaps[]): LapOption[] {
  const option = (source: LapSource, label: string): LapOption => ({ key: lapKey(source), source, label });
  const regular = laps
    .map((l, i) => (l.rule ? option({ kind: "regular", rule: l.rule }, `Every ${lapRuleText(l.rule)} over the whole activity, as ${i + 1}. ${activities[i].name}`) : null))
    .filter((o): o is LapOption => o !== null)
    .filter((o, i, all) => all.findIndex((x) => x.key === o.key) === i);
  const recorded =
    mode === "join"
      ? [option({ kind: "each" }, "Each part's own laps, one after another")]
      : laps
          .map((l, i) => ({ l, a: activities[i] }))
          .filter(({ l }) => l.count > 0)
          .map(({ l, a }) =>
            option(
              { kind: "part", activity: a.id },
              `The ${l.count} laps of ${activities.indexOf(a) + 1}. ${a.name}${l.rule ? ` (every ${lapRuleText(l.rule)})` : ""}`,
            ),
          );
  return [...regular, ...recorded];
}

/** `items` with the one at `index` moved by `by` places. */
export function moved<T>(items: T[], index: number, by: number): T[] {
  const to = index + by;
  if (to < 0 || to >= items.length) return items;
  const out = [...items];
  const [item] = out.splice(index, 1);
  out.splice(to, 0, item);
  return out;
}

/**
 * 4-state visual classification for a metadata field in a merge:
 * - `conflict` (red): both sides have differing non-empty values
 * - `existing_only` (orange): present only on the existing/base activity
 * - `incoming_only` (blue): new addition from an incoming (e.g. GC) activity
 * - `agree` (uncoloured): both sides have the exact same value
 */
export type FieldDiffKind = "conflict" | "existing_only" | "incoming_only" | "agree";

export function fieldDiffKind(p: MergeFieldProposal): FieldDiffKind {
  if (p.conflict) return "conflict";
  const base = p.values[0];
  const others = p.values.slice(1);
  const baseHas = base ? !base.empty : false;
  const otherHas = others.some((v) => !v.empty);
  if (baseHas && !otherHas) return "existing_only";
  if (!baseHas && otherHas) return "incoming_only";
  return "agree";
}

/** Cycles a field's choice when clicked directly (e.g. toggling between Existing and GC, or Combine for notes/keywords). */
export function nextFieldChoice(p: MergeFieldProposal, current: MergeFieldChoice | undefined): MergeFieldChoice {
  const options: MergeFieldChoice[] = p.values.map((v) => ({ kind: "part", activity: v.activity }));
  if (p.conflict && (p.field === "notes" || p.field === "keywords")) {
    options.push({ kind: "combine" });
  }
  if (options.length === 0) return { kind: "combine" };
  const idx = options.findIndex(
    (o) =>
      o.kind === current?.kind &&
      (o.kind === "combine" || (current?.kind === "part" && o.activity === current.activity)),
  );
  return options[(idx + 1) % options.length];
}
