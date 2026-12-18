// Table tiles: laps of an activity, strength sets, and the configurable
// activity table for date ranges.

import { get } from "svelte/store";
import type { ActivityPart, StreamChannel as Channel, Lap, SegmentEffort, Sport, StreamKey } from "../api/bindings";
import { nameOf, unitOf } from "../lib/metrics";
import type { DecodedSeries } from "../api/raw";
import { SPORT_COLOURS, activityTime, distance, duration, metric, rirText, speed, weight } from "../lib/format";
import { nestLaps } from "./laps";
import type { ChartContext, ChartType, ChosenRange } from "./types";
import { applyChoice, chooseByClick } from "./choice";
import { errors, esc, message, pick } from "./util";

/** A table; `attrs` gives rows attributes, such as a part's style above its laps. */
function tableHtml(head: string[], rows: string[][], numeric: boolean[] = [], attrs: string[] = []): string {
  const extra = (i: number) => (attrs[i] ? ` ${attrs[i]}` : "");
  return `<table>
    <thead><tr>${head.map((h, i) => `<th class="${numeric[i] ? "num" : ""}">${esc(h)}</th>`).join("")}</tr></thead>
    <tbody>${rows.map((r, ri) => `<tr${extra(ri)}>${r.map((c, i) => `<td class="${numeric[i] ? "num" : ""}">${c}</td>`).join("")}</tr>`).join("")}</tbody>
  </table>`;
}

/** Row attributes marking the stretch of seconds a row covers and its key, for hovering and choosing it. */
function spanAttrs(r: ChosenRange, style = ""): string {
  return `data-key="${esc(r.key)}" data-start="${r.start_s}" data-end="${r.end_s}" style="cursor:pointer;user-select:none;${style}"`;
}

/** Inline styles of a part's row and of the laps nested under it. */
const PART_ROW = "font-weight:600;background:color-mix(in srgb, var(--accent) 8%, transparent)";

function table(el: HTMLElement, head: string[], rows: string[][], numeric: boolean[] = []): HTMLTableElement {
  el.innerHTML = `<div style="overflow:auto;height:100%">${tableHtml(head, rows, numeric)}</div>`;
  return el.querySelector("table")!;
}

/** Mean of a full-resolution channel over `[a, b)` seconds. */
function lapMean(s: DecodedSeries | undefined, a: number, b: number): number | null {
  if (!s) return null;
  let sum = 0;
  let n = 0;
  for (let i = Math.max(0, Math.floor(a)); i < Math.min(s.y.length, Math.ceil(b)); i++) {
    if (Number.isFinite(s.y[i])) {
      sum += s.y[i];
      n++;
    }
  }
  return n > 0 ? sum / n : null;
}

const LAP_CHANNELS: Channel[] = ["hr", "power", "speed", "cadence", "distance"];

const RANGE_HEAD = ["Start", "Time", "Distance", "Avg HR", "Avg power", "Speed", "Cadence"];

/** Summary cells for `[a, b)` seconds: start, time, distance, HR, power, speed and cadence. */
function rangeCells(
  series: Map<StreamKey, DecodedSeries>,
  a: number,
  b: number,
  ctx: ChartContext,
  sport: Sport | null | undefined = ctx.activity?.sport,
): string[] {
  const dist = series.get("distance");
  const covered = dist ? (dist.y[Math.min(dist.y.length - 1, Math.floor(b))] ?? 0) - (dist.y[Math.floor(a)] ?? 0) : null;
  const hr = lapMean(series.get("hr"), a, b);
  const pw = lapMean(series.get("power"), a, b);
  const cad = lapMean(series.get("cadence"), a, b);
  const sp = covered !== null && b > a ? covered / (b - a) : lapMean(series.get("speed"), a, b);
  return [
    duration(a),
    duration(b - a),
    distance(covered, ctx.units, 2),
    hr === null ? "–" : String(Math.round(hr)),
    pw === null ? "–" : `${Math.round(pw)} W`,
    speed(sp, sport === ctx.activity?.sport ? ctx.units : ctx.unitsFor(sport), sport),
    cad === null ? "–" : String(Math.round(cad)),
  ];
}

export const lapsTable: ChartType<Record<string, never>> = {
  id: "laps-table",
  name: "Laps",
  scope: "activity",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests: (_c, ctx) =>
    ctx.activity
      ? [
          { kind: "laps", activity: ctx.activity.id },
          { kind: "streams", activity: ctx.activity.id, channels: LAP_CHANNELS, max_points: 1_000_000 },
          { kind: "activity-efforts", activity: ctx.activity.id },
        ]
      : [],
  mount(el, data, _config, ctx) {
    /** The laps and segments chosen in any list of the activity's pages. */
    let chosen: ChosenRange[] = [];
    /** Whether the plots have a selection, which Clear also clears. */
    let selected = false;
    let anchor: string | null = null;
    /** Each table's rows in order, for shift-click runs. */
    let groups: { laps: ChosenRange[]; segments: ChosenRange[] } = { laps: [], segments: [] };
    let distance: ArrayLike<number> | null = null;
    /** Rows' own backgrounds, to restore when unchosen. */
    const baseBackground = new WeakMap<HTMLElement, string>();

    /** Shows which rows are chosen, and Clear while any are. */
    function markChosen() {
      el.querySelectorAll<HTMLTableRowElement>("tr[data-key]").forEach((tr) => {
        if (!baseBackground.has(tr)) baseBackground.set(tr, tr.style.background);
        tr.style.background = chosen.some((c) => c.key === tr.dataset.key) ? "var(--selection)" : baseBackground.get(tr)!;
      });
      const clear = el.querySelector<HTMLButtonElement>("button.laps-clear");
      if (clear) clear.style.visibility = chosen.length > 0 || selected ? "visible" : "hidden";
    }

    function render(d: typeof data) {
      const laps: Lap[] = pick(d, "laps")?.laps ?? [];
      const efforts: SegmentEffort[] = pick(d, "activity-efforts")?.efforts ?? [];
      if (laps.length === 0 && efforts.length === 0) return message(el, errors(d)[0] ?? "No laps or segments.");
      const series = new Map((pick(d, "streams")?.series ?? []).map((s) => [s.channel, s]));
      const isTest = ctx.actions ? (get(ctx.actions.detail)?.activity.is_test ?? false) : false;
      const numeric = [false, ...RANGE_HEAD.map(() => true)];
      const testCell = (l: Lap) =>
        isTest ? [`<button data-lap="${l.idx}" title="Use this lap as a test interval for CP fitting">Test interval</button>`] : [];
      const lapRow = (l: Lap, label: string, sport?: Sport | null) => [
        label,
        ...rangeCells(series, l.start_s, l.end_s, ctx, sport ?? undefined),
        ...testCell(l),
      ];
      // A group's parts, each above its own laps; else the laps.
      const parts: ActivityPart[] = pick(d, "laps")?.parts ?? [];
      const { nested, loose } = nestLaps(laps, parts);
      const lapRows: string[][] = [];
      const lapAttrs: string[] = [];
      const lapItems: ChosenRange[] = [];
      const item = (key: string, label: string, r: { start_s: number; end_s: number }): ChosenRange => {
        const it = { key, label, start_s: r.start_s, end_s: r.end_s };
        lapItems.push(it);
        return it;
      };
      for (const { part, laps: own } of nested) {
        const colour = part.sport ? SPORT_COLOURS[part.sport] : "var(--muted)";
        lapRows.push([
          `<span style="display:inline-block;width:4px;height:1em;border-radius:2px;vertical-align:-2px;margin-right:6px;background:${colour}"></span>${esc(part.name)}`,
          ...rangeCells(series, part.start_s, part.end_s, ctx, part.sport ?? undefined),
          ...(isTest ? [""] : []),
        ]);
        lapAttrs.push(spanAttrs(item(`part:${part.idx}`, part.name, part), PART_ROW));
        own.forEach((l, k) => {
          lapRows.push(lapRow(l, `<span style="padding-left:16px">Lap ${k + 1}</span>`, part.sport));
          lapAttrs.push(spanAttrs(item(`lap:${l.idx}`, `Lap ${k + 1}`, l)));
        });
      }
      for (const l of parts.length ? loose : laps) {
        lapRows.push(lapRow(l, String(l.idx + 1)));
        lapAttrs.push(spanAttrs(item(`lap:${l.idx}`, `Lap ${l.idx + 1}`, l)));
      }
      const effortItems: ChosenRange[] = efforts.map((e) => ({
        key: `seg:${e.id}`,
        label: e.segment_name ?? `Segment ${e.segment_id}`,
        start_s: e.start_s,
        end_s: e.end_s,
      }));
      groups = { laps: lapItems, segments: effortItems };
      distance = series.get("distance")?.y ?? null;
      const effortRows = efforts.map((e) => {
        const name = esc(e.segment_name ?? `Segment ${e.segment_id}`);
        const label =
          e.segment_confirmed === false
            ? `<span style="display:inline-flex;align-items:center;gap:6px;padding:1px 6px;border:1px solid #d97706;border-radius:4px;background:rgba(245,158,11,0.14)">${name}<span style="color:#b45309;font-size:0.85em;font-weight:600">unconfirmed</span></span>`
            : name;
        return [label, ...rangeCells(series, e.start_s, e.end_s, ctx), e.vam === null ? "–" : `${Math.round(e.vam)} m/h`];
      });
      const bar = `<div style="display:flex;justify-content:flex-end;padding:2px 6px 0"><button type="button" class="laps-clear" title="Unchoose the laps and segments and show the whole activity">Clear</button></div>`;
      el.innerHTML = `<div style="overflow:auto;height:100%">${bar}${[
        lapRows.length ? tableHtml([parts.length ? "Part / lap" : "Lap", ...RANGE_HEAD, ...(isTest ? [""] : [])], lapRows, [...numeric, false], lapAttrs) : "",
        efforts.length
          ? `<h4 style="margin:10px 8px 4px">Segments</h4>${tableHtml(["Segment", ...RANGE_HEAD, "VAM"], effortRows, [...numeric, true], effortItems.map((e) => spanAttrs(e)))}`
          : "",
      ].join("")}</div>`;
      // Hovering a row lights its stretch up on the plots and the map.
      // Clicking one chooses it for every page (shift-click for a run,
      // cmd/ctrl-click to add; again, unchooses it).
      el.querySelectorAll<HTMLTableRowElement>("tr[data-start]").forEach((tr) => {
        tr.onmouseenter = () => ctx.setHoverRange?.({ start_s: Number(tr.dataset.start), end_s: Number(tr.dataset.end) });
        tr.onmouseleave = () => ctx.setHoverRange?.(null);
        tr.onclick = (e) => {
          const key = tr.dataset.key;
          if (!key || (e.target as HTMLElement).closest("button")) return;
          const group = key.startsWith("seg:") ? groups.segments : groups.laps;
          anchor = chooseByClick(ctx, chosen, anchor, group, key, e, distance);
        };
      });
      el.querySelectorAll<HTMLButtonElement>("button[data-lap]").forEach((b) => {
        b.onclick = () => ctx.actions?.addTestIntervalLap(Number(b.dataset.lap));
      });
      const clear = el.querySelector<HTMLButtonElement>("button.laps-clear");
      if (clear) clear.onclick = () => applyChoice(ctx, [], null);
      markChosen();
    }
    render(data);
    const unchosen = ctx.chosen?.subscribe((c) => {
      chosen = c;
      markChosen();
    });
    const unselected = ctx.selection.subscribe((s) => {
      selected = s !== null;
      markChosen();
    });
    return {
      update: (d) => render(d),
      resize() {},
      destroy: () => {
        unchosen?.();
        unselected();
        el.innerHTML = "";
      },
    };
  },
};

export const setsTable: ChartType<Record<string, never>> = {
  id: "sets-table",
  name: "Strength sets",
  scope: "activity",
  configSchema: { type: "object", properties: {} },
  defaultConfig: {},
  requests: (_c, ctx) => (ctx.activity ? [{ kind: "sets", activity: ctx.activity.id }] : []),
  mount(el, data, _config, ctx) {
    function render(d: typeof data) {
      const rows = pick(d, "sets")?.rows ?? [];
      if (rows.length === 0) return message(el, errors(d)[0] ?? "No strength sets in this activity.");
      table(
        el,
        ["#", "Exercise", "Reps", "Load", "RPE", "RIR", ""],
        rows.map(({ set }) => [
          String(set.set_idx + 1),
          esc(set.exercise_name),
          set.reps === null ? "–" : String(set.reps),
          weight(set.load_kg, ctx.units),
          set.rpe === null ? "–" : String(set.rpe),
          rirText(set.rir),
          set.warmup ? '<span class="muted">warm-up</span>' : "",
        ]),
        [true, false, true, true, true, true, false],
      );
    }
    render(data);
    return { update: (d) => render(d), resize() {}, destroy: () => void (el.innerHTML = "") };
  },
};

type TableConfig = { metrics: string[]; sports: string[]; sort: string; descending: boolean };

export const activityTable: ChartType<TableConfig> = {
  id: "table",
  name: "Activity table",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      metrics: { type: "array", title: "Columns", items: { type: "string" }, format: "metric" },
      sports: { type: "array", title: "Sports", items: { type: "string", enum: ["bike", "run", "swim", "walk", "hike", "row", "ski", "strength", "other"] } },
      sort: { type: "string", title: "Sort by", format: "metric" },
      descending: { type: "boolean", title: "Descending" },
    },
  },
  defaultConfig: { metrics: ["duration", "distance", "load", "np"], sports: [], sort: "date", descending: true },
  requests: (c, ctx) => [
    {
      kind: "activities",
      filter: { from: ctx.range?.from ?? null, to: ctx.range?.to ?? null, sports: c.sports as never },
      metrics: c.metrics,
    },
  ],
  mount(el, data, config, ctx) {
    let cfg = config;
    let sortKey = cfg.sort;
    let desc = cfg.descending;
    let current = data;
    function render() {
      const rows = [...(pick(current, "activities")?.rows ?? [])];
      if (rows.length === 0) return message(el, errors(current)[0] ?? "No activities in this range.");
      const key = (r: (typeof rows)[0]) => (sortKey === "date" ? r.activity.start_utc : (r.metrics[sortKey] ?? -Infinity));
      rows.sort((a, b) => (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0) * (desc ? -1 : 1));
      const t = table(
        el,
        ["Date", "Name", ...cfg.metrics.map(nameOf)],
        rows.map((r) => [
          activityTime(r.activity.start_utc, r.activity.tz_offset_s),
          `<a href="#" data-open="${r.activity.id}">${esc(r.activity.name)}</a>`,
          ...cfg.metrics.map((m) => metric(r.metrics[m], unitOf(m), ctx.unitsFor(r.activity.sport, r.activity.sub_sport), r.activity.sport)),
        ]),
        [false, false, ...cfg.metrics.map(() => true)],
      );
      t.querySelectorAll<HTMLElement>("th").forEach((th, i) => {
        th.style.cursor = "pointer";
        th.onclick = () => {
          const k = i === 0 ? "date" : i === 1 ? sortKey : cfg.metrics[i - 2];
          desc = k === sortKey ? !desc : true;
          sortKey = k;
          render();
        };
      });
      t.querySelectorAll<HTMLAnchorElement>("a[data-open]").forEach((a) => {
        a.onclick = (e) => {
          e.preventDefault();
          ctx.openActivity(Number(a.dataset.open));
        };
      });
    }
    render();
    return {
      update(d, c) {
        current = d;
        cfg = c;
        render();
      },
      resize() {},
      destroy: () => void (el.innerHTML = ""),
    };
  },
};
