// The numbers of a stretch of an activity (distance, pace or speed, HR,
// power, ...), shown under the lap lists of the plots and the map: the lap
// or segment the pointer is over, else the laps chosen in any list, else
// a brushed selection, else the whole activity. Built-in charts only, as
// it reads `range_stats` through the host's actions.

import type { RangeStats } from "../api/bindings";
import { distance, duration, elevation, speed } from "../lib/format";
import type { Units } from "../lib/format";
import { speedShow } from "../lib/pace";
import type { SpeedOf } from "../lib/pace";
import type { ChartContext, ChosenRange, SecondsRange } from "./types";
import { chosenLabel, chosenSpan } from "./choice";
import { esc, nearestIndex } from "./util";

/** The stretch the pane shows, in seconds after the start, or null for the whole activity. */
export type Focus = { kind: "hover" | "chosen" | "selection"; range: SecondsRange; label?: string | null } | null;

/** The pane's rows: a label and its value, for the numbers the stretch has. */
export function statRows(s: RangeStats, units: Units, sport: SpeedOf): { label: string; value: string }[] {
  const ch = (c: string) => s.channels.find((x) => x.channel === c);
  const base = typeof sport === "object" ? sport?.sport : sport;
  const foot = base === "run" || base === "walk" || base === "hike";
  const round = (v: number | null | undefined, unit = "") => (v == null ? null : `${Math.round(v)}${unit}`);
  const rows: [string, string | null][] = [
    ["Time", duration(s.duration_s)],
    ["Moving", s.moving_s > 0 && s.moving_s < s.duration_s - 1 ? duration(s.moving_s) : null],
    ["Distance", s.distance_m ? distance(s.distance_m, units, 2) : null],
    [speedShow(sport, units) === "speed" ? "Speed" : "Pace", s.distance_m && s.duration_s > 0 ? speed(s.distance_m / s.duration_s, units, sport) : null],
    ["GAP", s.avg_gap_speed && foot ? speed(s.avg_gap_speed, units, sport) : null],
    ["HR", ch("hr")?.avg != null ? `${round(ch("hr")!.avg)} / ${round(ch("hr")!.max)} bpm` : null],
    ["Power", round(ch("power")?.avg, " W")],
    ["NP", round(s.np, " W")],
    ["W/kg", s.np_wkg != null ? s.np_wkg.toFixed(2) : s.avg_power_wkg != null ? s.avg_power_wkg.toFixed(2) : null],
    ["Cadence", round(ch("cadence")?.avg)],
    ["Work", round(s.work_kj, " kJ")],
    ["Ascent", s.ascent_m ? `↑ ${elevation(s.ascent_m, units)}` : null],
    ["VAM", s.vam && s.ascent_m && s.ascent_m > 20 ? `${Math.round(s.vam)} m/h` : null],
    ["HR drift", s.drift ? `${s.drift.percent.toFixed(1)} %` : null],
  ];
  return rows.filter((r): r is [string, string] => r[1] !== null).map(([label, value]) => ({ label, value }));
}

/**
 * A selection in x-axis units as seconds: on the distance axis, through
 * the distance a second.
 */
export function selectionSeconds(sel: [number, number], xAxis: ChartContext["xAxis"], distanceBySecond: ArrayLike<number> | null): SecondsRange | null {
  if (xAxis === "time") return { start_s: sel[0], end_s: sel[1] };
  if (!distanceBySecond || distanceBySecond.length === 0) return null;
  return { start_s: nearestIndex(distanceBySecond, sel[0]), end_s: nearestIndex(distanceBySecond, sel[1]) };
}

export type StatsPaneOptions = {
  /** Distance a second, to read selections on the distance axis. */
  distance: () => ArrayLike<number> | null;
  /** What a stretch is called, such as "Lap 3", when it is one of the owner's rows. */
  labelFor?: (r: SecondsRange) => string | null;
};

/** The pane: an element to place, updated as the pointer and selection move, and its teardown. */
export function rangeStatsPane(ctx: ChartContext, opts: StatsPaneOptions): { el: HTMLElement; destroy(): void } {
  const el = document.createElement("div");
  el.className = "range-stats";
  const rangeStats = ctx.actions?.rangeStats;
  if (!rangeStats || !ctx.activity) return { el, destroy() {} };
  const sport = ctx.activity;
  const cache = new Map<string, Promise<RangeStats>>();
  let hovered: SecondsRange | null = null;
  let chosen: ChosenRange[] = [];
  let selected: [number, number] | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  const focus = (): Focus => {
    if (hovered) return { kind: "hover", range: hovered };
    const span = chosenSpan(chosen);
    if (span) return { kind: "chosen", range: span, label: chosenLabel(chosen) };
    const s = selected ? selectionSeconds(selected, ctx.xAxis, opts.distance()) : null;
    return s && s.end_s > s.start_s ? { kind: "selection", range: s } : null;
  };

  const title = (f: Focus): string => {
    if (!f) return "Whole activity";
    const name = f.label ?? opts.labelFor?.(f.range);
    if (name) return name;
    const span = `${duration(f.range.start_s)}–${duration(f.range.end_s)}`;
    return f.kind === "selection" ? `Selection ${span}` : span;
  };

  async function show() {
    const mine = ++seq;
    const f = focus();
    // The backend stops at the activity's end, so the whole is 0 to beyond it.
    const [a, b] = f ? [Math.floor(f.range.start_s), Math.ceil(f.range.end_s)] : [0, 1e9];
    const key = `${a}-${b}`;
    if (!cache.has(key)) cache.set(key, rangeStats!(a, b));
    try {
      const s = await cache.get(key)!;
      if (mine !== seq) return;
      const rows = statRows(s, ctx.units, sport)
        .map((r) => `<span class="rs-label">${esc(r.label)}</span><span class="rs-value">${esc(r.value)}</span>`)
        .join("");
      el.innerHTML = `<div class="rs-title">${esc(title(f))}</div><div class="rs-grid">${rows}</div>`;
    } catch {
      cache.delete(key);
      if (mine === seq) el.innerHTML = `<div class="rs-title">${esc(title(f))}</div><p class="muted">No numbers for this stretch.</p>`;
    }
  }

  // Moving over a list of laps passes many rows; wait for the pointer to settle.
  const soon = () => {
    clearTimeout(timer);
    timer = setTimeout(show, 60);
  };

  const subs = [
    ctx.selection.subscribe((s) => {
      selected = s;
      soon();
    }),
  ];
  if (ctx.hoverRange) {
    subs.push(
      ctx.hoverRange.subscribe((r) => {
        hovered = r;
        soon();
      }),
    );
  }
  if (ctx.chosen) {
    subs.push(
      ctx.chosen.subscribe((c) => {
        chosen = c;
        soon();
      }),
    );
  }
  return {
    el,
    destroy() {
      clearTimeout(timer);
      seq++;
      subs.forEach((u) => u());
    },
  };
}
