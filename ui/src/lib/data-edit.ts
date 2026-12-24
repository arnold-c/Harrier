// Editing an activity's samples in a grid: columns that show each stream
// in the user's units, filling a range from the cells above it as a
// spreadsheet's fill handle does, tab-separated copy and paste, and the
// edits (and their undoing) as the backend's edit operations.

import type { Anomaly, AnomalyKind, DataRequest, EditCell, EditOp, LengthFlag, StreamKey, SwimLength } from "../api/bindings";
import type { DecodedSeries } from "../api/raw";
import type { Units } from "./format";
import { duration } from "./format";
import { PACE_UNITS } from "./pace";
import type { SpeedShow } from "./pace";

const KM_PER_MI = 1.609344;
const FT_PER_M = 3.28084;

/** How one stream reads and is typed in the grid. */
export type Column = {
  stream: StreamKey;
  label: string;
  /** The shown number for a stored value (SI); NaN for a gap. */
  shown(si: number): number;
  /** The stored value (SI) for a shown number. */
  stored(shown: number): number;
  /** Text for a shown number. */
  text(shown: number): string;
  /** A shown number from typed text; null for a gap (empty text); undefined when it does not read. */
  parse(text: string): number | null | undefined;
};

function numberColumn(stream: StreamKey, label: string, digits: number, scale = 1): Column {
  return {
    stream,
    label,
    shown: (si) => si * scale,
    stored: (shown) => shown / scale,
    text: (v) => (Number.isFinite(v) ? v.toFixed(digits) : ""),
    parse: parseNumber,
  };
}

function parseNumber(text: string): number | null | undefined {
  const t = text.trim();
  if (t === "") return null;
  const v = Number(t.replace(",", "."));
  return Number.isFinite(v) ? v : undefined;
}

/** "m:ss" or "h:mm:ss" (or plain seconds) as seconds. */
export function parseDuration(text: string): number | null | undefined {
  const t = text.trim();
  if (t === "") return null;
  const parts = t.split(":").map((p) => Number(p.replace(",", ".")));
  if (parts.length > 3 || parts.some((p) => !Number.isFinite(p) || p < 0)) return undefined;
  return parts.reduce((acc, p) => acc * 60 + p, 0);
}

/** Speed as pace per `show`'s distance: seconds shown as m:ss. */
function paceColumn(show: Exclude<SpeedShow, "speed">): Column {
  const metres = PACE_UNITS[show].metres;
  return {
    stream: "speed",
    label: `Pace (${PACE_UNITS[show].label.replace(/^min/, "")})`,
    shown: (si) => (si > 0 ? metres / si : NaN),
    stored: (shown) => (shown > 0 ? metres / shown : 0),
    text: (v) => (Number.isFinite(v) ? duration(v) : ""),
    parse: parseDuration,
  };
}

/** The column for a stream, in `units`, speed as `show` says. */
export function columnFor(stream: StreamKey, units: Units, show: SpeedShow): Column {
  const imperial = units === "imperial";
  switch (stream) {
    case "hr":
      return numberColumn(stream, "HR (bpm)", 0);
    case "power":
      return numberColumn(stream, "Power (W)", 0);
    case "cadence":
      return numberColumn(stream, "Cadence", 0);
    case "speed":
      if (show !== "speed") return paceColumn(show);
      return imperial ? numberColumn(stream, "Speed (mph)", 2, 3.6 / KM_PER_MI) : numberColumn(stream, "Speed (km/h)", 2, 3.6);
    case "distance":
      return imperial
        ? numberColumn(stream, "Distance (mi)", 3, 1 / 1000 / KM_PER_MI)
        : numberColumn(stream, "Distance (km)", 3, 1 / 1000);
    case "alt":
      return imperial ? numberColumn(stream, "Altitude (ft)", 0, FT_PER_M) : numberColumn(stream, "Altitude (m)", 1);
    case "temp":
      return numberColumn(stream, "Temp (°C)", 1);
    case "lat":
      return numberColumn(stream, "Latitude", 6);
    case "lon":
      return numberColumn(stream, "Longitude", 6);
    default:
      return numberColumn(stream, String(stream), 2);
  }
}

/**
 * Requests as a page should resolve them: streams of the activity being
 * edited (`editing`) load with the editor's draft, unless a request asks
 * for other edits.
 */
export function withDraft(requests: DataRequest[], editing: number | null): DataRequest[] {
  if (editing === null) return requests;
  return requests.map((r) => (r.kind === "streams" && r.activity === editing && r.edits === undefined ? { ...r, edits: "draft" } : r));
}

/** The streams the grid offers, in this order, of those an activity has. */
export const EDITABLE: readonly StreamKey[] = ["hr", "speed", "power", "cadence", "distance", "alt", "temp", "lat", "lon"];

/** A series from a streams request as one value a second over `length` seconds, gaps NaN. */
export function dense(series: DecodedSeries | undefined, length: number): Float32Array {
  const out = new Float32Array(length).fill(NaN);
  if (!series) return out;
  for (let i = 0; i < series.x.length; i++) {
    const t = Math.round(series.x[i]);
    if (t >= 0 && t < length && Number.isFinite(series.y[i])) out[t] = series.y[i];
  }
  return out;
}

/** A rectangle of cells, rows and columns inclusive, in any order. */
export type CellRange = { r0: number; c0: number; r1: number; c1: number };

/** The range with its corners ordered: top-left first. */
export function ordered(r: CellRange): CellRange {
  return { r0: Math.min(r.r0, r.r1), c0: Math.min(r.c0, r.c1), r1: Math.max(r.r0, r.r1), c1: Math.max(r.c0, r.c1) };
}

/**
 * Values for `count` cells after `seed`, as a spreadsheet's fill handle
 * makes them: one value is copied; several continue their straight-line
 * trend (for two, their step). `copy` repeats the seed as it is instead.
 * Gaps in the seed are left out of the trend and copied as gaps.
 */
export function fillValues(seed: number[], count: number, copy = false): number[] {
  const known = seed.map((v, i) => [i, v] as const).filter(([, v]) => Number.isFinite(v));
  if (copy || known.length < 2) {
    return Array.from({ length: count }, (_, k) => (known.length === 1 && !copy ? known[0][1] : seed[k % seed.length]));
  }
  const n = known.length;
  const mx = known.reduce((s, [i]) => s + i, 0) / n;
  const my = known.reduce((s, [, v]) => s + v, 0) / n;
  const sxx = known.reduce((s, [i]) => s + (i - mx) ** 2, 0);
  const sxy = known.reduce((s, [i, v]) => s + (i - mx) * (v - my), 0);
  const slope = sxx > 0 ? sxy / sxx : 0;
  return Array.from({ length: count }, (_, k) => my + slope * (seed.length + k - mx));
}

/** A cell of the grid, by row (second) and column. */
export type Cell = { row: number; col: number };

/**
 * Where a key moves the grid's active cell from `at`, kept within
 * `rows` × `cols`; null for a key that moves nothing. Arrows step one
 * cell (with ⌘, to the edge), Page Up and Down a screen of `page` rows,
 * Home and End to the row's first and last column (with ⌘, the grid's
 * first and last cell), and Tab right (with Shift, left).
 */
export function cellAfterKey(
  key: string,
  at: Cell,
  size: { rows: number; cols: number; page: number },
  mods: { meta: boolean; shift: boolean },
): Cell | null {
  const edge = (n: number) => (mods.meta ? n * Math.max(size.rows, size.cols) : n);
  let { row, col } = at;
  switch (key) {
    case "ArrowUp":
      row -= edge(1);
      break;
    case "ArrowDown":
      row += edge(1);
      break;
    case "ArrowLeft":
      col -= edge(1);
      break;
    case "ArrowRight":
      col += edge(1);
      break;
    case "PageUp":
      row -= size.page;
      break;
    case "PageDown":
      row += size.page;
      break;
    case "Home":
      col = 0;
      if (mods.meta) row = 0;
      break;
    case "End":
      col = size.cols - 1;
      if (mods.meta) row = size.rows - 1;
      break;
    case "Tab":
      col += mods.shift ? -1 : 1;
      break;
    default:
      return null;
  }
  return {
    row: Math.max(0, Math.min(size.rows - 1, row)),
    col: Math.max(0, Math.min(size.cols - 1, col)),
  };
}

/** Rows of tab-separated text, as a spreadsheet copies cells. */
export function toTsv(rows: string[][]): string {
  return rows.map((r) => r.join("\t")).join("\n");
}

/** Cells of pasted text: rows by line, columns by tab (or comma when there is no tab). */
export function fromTsv(text: string): string[][] {
  const lines = text.replace(/\r\n?/g, "\n").replace(/\n$/, "").split("\n");
  const sep = text.includes("\t") ? "\t" : ",";
  return lines.map((l) => l.split(sep));
}

/** One stream's values and which were edited, as the grid holds them. */
export type GridStream = { values: Float32Array; edited: Uint8Array; read: Float32Array };

/**
 * The edit that writes `values` (stored units; NaN a gap) into `stream`
 * from `start`, and the edit that undoes it, from the cells as they are.
 */
export function writeEdits(stream: StreamKey, g: GridStream, start: number, values: number[]): { op: EditOp; undo: EditOp } {
  const cells: EditCell[] = values.map((v) => ({ value: Number.isFinite(v) ? v : null, edited: true }));
  const before: EditCell[] = values.map((_, k) => {
    const v = g.values[start + k];
    return { value: Number.isFinite(v) ? v : null, edited: g.edited[start + k] === 1 };
  });
  return {
    op: { op: "write", stream, start, cells },
    undo: { op: "write", stream, start, cells: before },
  };
}

/** The edit taking cells `start..end` of `stream` back to the file's values, and its undoing. */
export function revertEdits(stream: StreamKey, g: GridStream, start: number, end: number): { op: EditOp; undo: EditOp } {
  const n = end - start;
  const before: EditCell[] = Array.from({ length: n }, (_, k) => {
    const v = g.values[start + k];
    return { value: Number.isFinite(v) ? v : null, edited: g.edited[start + k] === 1 };
  });
  return {
    op: { op: "write", stream, start, cells: before.map(() => ({ value: null, edited: false })) },
    undo: { op: "write", stream, start, cells: before },
  };
}

/** Applies a write to the grid's copy, so it shows at once. */
export function applyWrite(g: GridStream, op: Extract<EditOp, { op: "write" }>): void {
  op.cells.forEach((c, k) => {
    const i = op.start + k;
    if (i >= g.values.length) return;
    g.edited[i] = c.edited ? 1 : 0;
    g.values[i] = c.edited ? (c.value ?? NaN) : g.read[i];
  });
}

/** Scales speeds so their sum (the distance covered) comes to `metres`; gaps stay. */
export function scaledToDistance(values: number[], metres: number): number[] {
  const covered = values.reduce((s, v) => s + (Number.isFinite(v) && v > 0 ? v : 0), 0);
  if (covered <= 0) return values;
  const k = metres / covered;
  return values.map((v) => (Number.isFinite(v) ? v * k : v));
}

/** A swum length's pace per 100 m (or 100 yd), seconds; null at rest or without a pool length. */
export function lengthPace(l: SwimLength, poolM: number | null, units: Units): number | null {
  if (!l.active || !poolM || poolM <= 0 || l.duration_s <= 0) return null;
  const per = units === "imperial" ? 91.44 : 100;
  return (l.duration_s * per) / poolM;
}

/** What a length's flag says, for its row. */
export function lengthFlagText(f: LengthFlag): string {
  const times = `${f.ratio.toFixed(1)}× the time of the lengths around it`;
  return f.kind === "missed_turn" ? `Looks like two lengths (${times}): split it` : `Looks like part of a length (${times}): merge it`;
}

export const ANOMALY_LABELS: Readonly<Record<AnomalyKind, string>> = {
  out_of_range: "Out of range",
  spike: "Spike",
  jump: "Jump",
  stuck: "Stuck value",
  dropout: "Dropout",
  backwards: "Going backwards",
  speed_distance: "Speed against distance",
  cadence_lock: "HR locked to cadence",
};

/** The stream a flag marks in the grid: position flags mark latitude and longitude. */
export function anomalyStreams(a: Anomaly): StreamKey[] {
  return a.channel === "lat" ? ["lat", "lon"] : [a.channel];
}

/** For each stream, the kinds flagged at each second (sparse). */
export function flagsByCell(anomalies: Anomaly[]): Map<StreamKey, Map<number, AnomalyKind>> {
  const out = new Map<StreamKey, Map<number, AnomalyKind>>();
  for (const a of anomalies) {
    for (const s of anomalyStreams(a)) {
      const m = out.get(s) ?? new Map<number, AnomalyKind>();
      for (let i = a.start; i < a.end; i++) if (!m.has(i)) m.set(i, a.kind);
      out.set(s, m);
    }
  }
  return out;
}
