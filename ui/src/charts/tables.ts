// Table tiles: laps of an activity, strength sets, and the configurable
// activity table for date ranges.

import { get } from "svelte/store";
import type { StreamChannel as Channel, Lap, SegmentEffort, StreamKey } from "../api/bindings";
import { nameOf, unitOf } from "../lib/metrics";
import type { DecodedSeries } from "../api/raw";
import { activityTime, distance, duration, metric, rirText, speed, weight } from "../lib/format";
import type { ChartContext, ChartType } from "./types";
import { errors, esc, message, pick } from "./util";

function tableHtml(head: string[], rows: string[][], numeric: boolean[] = []): string {
  return `<table>
    <thead><tr>${head.map((h, i) => `<th class="${numeric[i] ? "num" : ""}">${esc(h)}</th>`).join("")}</tr></thead>
    <tbody>${rows.map((r) => `<tr>${r.map((c, i) => `<td class="${numeric[i] ? "num" : ""}">${c}</td>`).join("")}</tr>`).join("")}</tbody>
  </table>`;
}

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
function rangeCells(series: Map<StreamKey, DecodedSeries>, a: number, b: number, ctx: ChartContext): string[] {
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
    speed(sp, ctx.units, ctx.activity?.sport),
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
    function render(d: typeof data) {
      const laps: Lap[] = pick(d, "laps")?.laps ?? [];
      const efforts: SegmentEffort[] = pick(d, "activity-efforts")?.efforts ?? [];
      if (laps.length === 0 && efforts.length === 0) return message(el, errors(d)[0] ?? "No laps or segments.");
      const series = new Map((pick(d, "streams")?.series ?? []).map((s) => [s.channel, s]));
      const isTest = ctx.actions ? (get(ctx.actions.detail)?.activity.is_test ?? false) : false;
      const numeric = [false, ...RANGE_HEAD.map(() => true)];
      const lapRows = laps.map((l) => [
        String(l.idx + 1),
        ...rangeCells(series, l.start_s, l.end_s, ctx),
        ...(isTest ? [`<button data-lap="${l.idx}" title="Use this lap as a test interval for CP fitting">Test interval</button>`] : []),
      ]);
      const effortRows = efforts.map((e) => {
        const name = esc(e.segment_name ?? `Segment ${e.segment_id}`);
        const label =
          e.segment_confirmed === false
            ? `<span style="display:inline-flex;align-items:center;gap:6px;padding:1px 6px;border:1px solid #d97706;border-radius:4px;background:rgba(245,158,11,0.14)">${name}<span style="color:#b45309;font-size:0.85em;font-weight:600">unconfirmed</span></span>`
            : name;
        return [label, ...rangeCells(series, e.start_s, e.end_s, ctx), e.vam === null ? "–" : `${Math.round(e.vam)} m/h`];
      });
      el.innerHTML = `<div style="overflow:auto;height:100%">${[
        laps.length ? tableHtml(["Lap", ...RANGE_HEAD, ...(isTest ? [""] : [])], lapRows, [...numeric, false]) : "",
        efforts.length ? `<h4 style="margin:10px 8px 4px">Segments</h4>${tableHtml(["Segment", ...RANGE_HEAD, "VAM"], effortRows, [...numeric, true])}` : "",
      ].join("")}</div>`;
      el.querySelectorAll<HTMLButtonElement>("button[data-lap]").forEach((b) => {
        b.onclick = () => ctx.actions?.addTestIntervalLap(Number(b.dataset.lap));
      });
    }
    render(data);
    return { update: (d) => render(d), resize() {}, destroy: () => void (el.innerHTML = "") };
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
