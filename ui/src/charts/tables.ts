// Table tiles: laps of an activity, strength sets, and the configurable
// activity table for date ranges.

import { get } from "svelte/store";
import type { StreamChannel as Channel, Lap } from "../api/bindings";
import { nameOf, unitOf } from "../lib/metrics";
import type { DecodedSeries } from "../api/raw";
import { activityTime, distance, duration, metric, speed, weight } from "../lib/format";
import type { ChartType } from "./types";
import { errors, message, pick } from "./util";

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
}

function table(el: HTMLElement, head: string[], rows: string[][], numeric: boolean[] = []): HTMLTableElement {
  el.innerHTML = `<div style="overflow:auto;height:100%"><table>
    <thead><tr>${head.map((h, i) => `<th class="${numeric[i] ? "num" : ""}">${esc(h)}</th>`).join("")}</tr></thead>
    <tbody>${rows.map((r) => `<tr>${r.map((c, i) => `<td class="${numeric[i] ? "num" : ""}">${c}</td>`).join("")}</tr>`).join("")}</tbody>
  </table></div>`;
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
        ]
      : [],
  mount(el, data, _config, ctx) {
    function render(d: typeof data) {
      const laps: Lap[] = pick(d, "laps")?.laps ?? [];
      if (laps.length === 0) return message(el, errors(d)[0] ?? "No laps.");
      const series = new Map((pick(d, "streams")?.series ?? []).map((s) => [s.channel, s]));
      const dist = series.get("distance");
      const isTest = ctx.actions ? (get(ctx.actions.detail)?.activity.is_test ?? false) : false;
      const t = table(
        el,
        ["Lap", "Start", "Time", "Distance", "Avg HR", "Avg power", "Speed", "Cadence", ...(isTest ? [""] : [])],
        laps.map((l) => {
          const dLap = dist ? (dist.y[Math.min(dist.y.length - 1, Math.floor(l.end_s))] ?? 0) - (dist.y[Math.floor(l.start_s)] ?? 0) : null;
          const hr = lapMean(series.get("hr"), l.start_s, l.end_s);
          const pw = lapMean(series.get("power"), l.start_s, l.end_s);
          const cad = lapMean(series.get("cadence"), l.start_s, l.end_s);
          const sp = dLap !== null && l.end_s > l.start_s ? dLap / (l.end_s - l.start_s) : lapMean(series.get("speed"), l.start_s, l.end_s);
          return [
            String(l.idx + 1),
            duration(l.start_s),
            duration(l.end_s - l.start_s),
            distance(dLap, ctx.units, 2),
            hr === null ? "–" : String(Math.round(hr)),
            pw === null ? "–" : `${Math.round(pw)} W`,
            speed(sp, ctx.units, ctx.activity?.sport),
            cad === null ? "–" : String(Math.round(cad)),
            ...(isTest ? [`<button data-lap="${l.idx}" title="Use this lap as a test interval for CP fitting">Test interval</button>`] : []),
          ];
        }),
        [false, true, true, true, true, true, true, true, false],
      );
      t.querySelectorAll<HTMLButtonElement>("button[data-lap]").forEach((b) => {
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
          set.rir === null ? "–" : String(set.rir),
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
          ...cfg.metrics.map((m) => metric(r.metrics[m], unitOf(m), ctx.units, r.activity.sport)),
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
