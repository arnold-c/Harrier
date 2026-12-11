// Summary page tile: headline numbers, RPE, body weight, workout zone and
// code, the aerobic and anaerobic threshold tests (with saving their
// thresholds), test marking, test intervals and the Markdown notes field
// (saved as you type).
// Uses host actions, so it is built-in only.

import type { Unsubscriber } from "svelte/store";
import type { ActivityDetail, MetricInfo } from "../api/bindings";
import { autocomplete } from "../lib/autocomplete";
import type { Autocomplete } from "../lib/autocomplete";
import { debounce, renderMarkdown } from "../lib/markdown";
import { WORKOUT_ZONES, distance, duration, elevation, fromKg, metric, placeName, speed, toKg } from "../lib/format";
import type { Units } from "../lib/format";
import type { ChartType, DataResult, HostActions } from "./types";
import { esc, message } from "./util";

type Config = { metrics: string[] };

/** Headline metrics in display order, with their units. */
const HEADLINE: [string, string, MetricInfo["unit"]][] = [
  ["avg_hr", "Avg HR", "bpm"],
  ["max_hr", "Max HR", "bpm"],
  ["avg_power", "Avg power", "watts"],
  ["np", "NP", "watts"],
  ["if", "IF", "ratio"],
  ["tss", "TSS", "score"],
  ["rtss", "rTSS", "score"],
  ["hrtss", "hrTSS", "score"],
  ["load", "Load", "score"],
  ["work", "Work", "kilojoules"],
  ["hr_drift", "HR drift", "percent"],
  ["np_wkg", "NP/kg", "watts_per_kg"],
  ["avg_cadence", "Cadence", "rpm"],
  ["session_rpe_load", "sRPE load", "score"],
  ["tonnage", "Tonnage", "kilograms"],
  ["hard_sets", "Hard sets", "count"],
  ["weight", "Weight used", "kilograms"],
];

/** `<option>`s for `[value, label]` pairs, with `current` selected. */
function options(pairs: [string, string][], current: string): string {
  return pairs.map(([v, label]) => `<option value="${v}" ${v === current ? "selected" : ""}>${esc(label)}</option>`).join("");
}

const RPES: [string, string][] = [["", "–"], ...Array.from({ length: 10 }, (_, i): [string, string] => [String(i + 1), String(i + 1)])];
/** A workout zone's name: from the activity's zone set where it has one (with its system's own name), else the generic one. */
export function zoneLabel(zone: number, names: string[] | null): string {
  return names?.[zone - 1] ?? WORKOUT_ZONES.find((z) => z.zone === zone)?.label ?? `Z${zone}`;
}

/** The zone choices: the zone set's zones (or all), and the current one. */
function zoneOptions(names: string[] | null, current: number | null): [string, string][] {
  const zones = WORKOUT_ZONES.map((z) => z.zone).filter((z) => !names || z <= names.length || z === current);
  return [["", "–"], ...zones.map((z): [string, string] => [String(z), zoneLabel(z, names)])];
}

/** The zone names of an activity-zones result. */
function zoneNames(data: DataResult[]): string[] | null {
  const r = data.find((d) => d.kind === "activity-zones");
  return r?.kind === "activity-zones" ? (r.zones?.set.names ?? null) : null;
}

/** Drift marking the aerobic threshold (Uphill Athlete), %. */
export const AET_DRIFT: [number, number] = [3.5, 5];

/** What an AeT test's drift says, and whether its start is the aerobic threshold. */
export function aetVerdict(drift: number): { found: boolean; text: string } {
  if (drift < AET_DRIFT[0]) return { found: false, text: "Below the aerobic threshold: retest starting about 5 bpm higher." };
  if (drift > AET_DRIFT[1]) return { found: false, text: "Above the aerobic threshold: retest starting lower." };
  return { found: true, text: "The heart rate it started at is your aerobic threshold." };
}

/** The AeT test stretch with its drift and what it found, if the activity has one. */
function aetTest(m: Record<string, number>, a: ActivityDetail["activity"], u: Units): string {
  if (m.aet_drift === undefined) return "";
  const at = [m.aet_power !== undefined ? metric(m.aet_power, "watts", u) : null, m.aet_speed !== undefined ? speed(m.aet_speed, u, a.sport) : null].filter(Boolean);
  const v = aetVerdict(m.aet_drift);
  return `<div class="aet${v.found ? " found" : ""}">
    <b>AeT test</b>
    <span class="muted">${duration(m.aet_start)}–${duration(m.aet_start + m.aet_duration)}, drift ${m.aet_drift.toFixed(1)} %</span>
    <span>· ${Math.round(m.aet_hr)} bpm${at.length ? ` at ${esc(at.join(" / "))}` : ""}. ${esc(v.text)}</span>
    <button class="save-aet${v.found ? " primary" : ""}">Save as AeT…</button>
  </div>`;
}

/** Whether to offer the hardest half hour as the anaerobic threshold: on a test, or above the LTHR in effect. */
export function offersAnt(m: Record<string, number>, isTest: boolean): boolean {
  return m.ant_hr !== undefined && (isTest || (m.ant_hr_over_lthr ?? 0) > 0);
}

/** The hardest half hour as an AnT test, if it is worth offering. */
function antTest(m: Record<string, number>, a: ActivityDetail["activity"], u: Units): string {
  if (!offersAnt(m, a.is_test)) return "";
  const at = [m.ant_power !== undefined ? metric(m.ant_power, "watts", u) : null, m.ant_speed !== undefined ? speed(m.ant_speed, u, a.sport) : null].filter(Boolean);
  const why = a.is_test ? "Marked as a test effort." : `${Math.round(m.ant_hr_over_lthr)} bpm above your LTHR.`;
  return `<div class="aet found">
    <b>AnT test</b>
    <span class="muted">hardest 30 min from ${duration(m.ant_start)}</span>
    <span>· ${Math.round(m.ant_hr)} bpm${at.length ? ` at ${esc(at.join(" / "))}` : ""}. ${esc(why)}</span>
    <button class="save-ant primary">Save as AnT…</button>
  </div>`;
}

/** A weight in kg as typed in the user's units; blank for none. */
const weightText = (kg: number | null | undefined, units: Units) => (kg ? fromKg(kg, units).toFixed(1) : "");

/** The field for the activity's own weight, showing the weight it uses otherwise. */
function weightField(own: number | null, used: number | undefined, units: Units): string {
  const unit = units === "imperial" ? "lb" : "kg";
  const title =
    "Body weight for this activity's W/kg and other per-kg metrics. Leave it empty to use the latest weight entry on or before its date" +
    (own === null && used ? ` (${weightText(used, units)} ${unit}).` : ".");
  return `<label class="weight" title="${esc(title)}">Weight
    <input class="weight-kg" type="number" min="0" step="0.1" aria-label="Body weight for this activity"
      value="${weightText(own, units)}" placeholder="${weightText(used, units)}"> ${unit}</label>`;
}

export const activitySummary: ChartType<Config> = {
  id: "activity-summary",
  name: "Activity summary",
  scope: "activity",
  configSchema: {
    type: "object",
    properties: { metrics: { type: "array", title: "Extra metrics", items: { type: "string" }, format: "metric" } },
  },
  defaultConfig: { metrics: [] },
  requests: (_c, ctx) => (ctx.activity ? [{ kind: "activity-zones", activity: ctx.activity.id }] : []),

  mount(el, data, config, ctx) {
    let cfg = config;
    let detail: ActivityDetail | null = null;
    let names = zoneNames(data);
    if (!ctx.actions) {
      message(el, "The summary is only available as a built-in tile.");
      return { update() {}, resize() {}, destroy() {} };
    }
    const actions: HostActions = ctx.actions;
    const save = debounce((notes: string) => actions.updateActivity({ notes_md: notes }), 600);
    let suggest: Autocomplete | null = null;

    function saveCode(text: string) {
      const code = text.trim() || null;
      if (detail && code !== detail.activity.workout_code) actions.updateActivity({ workout_code: code });
    }

    function saveKeywords(text: string) {
      if (!detail) return;
      const parsed = text
        .split(/[,;\n]+/)
        .map((k) => k.trim())
        .filter(Boolean);
      const prev = detail.activity.keywords ?? [];
      if (parsed.length !== prev.length || parsed.some((k, i) => k !== prev[i])) {
        actions.updateActivity({ keywords: parsed });
      }
    }

    /** True while the notes, workout code or keywords are being edited. */
    function editing(): boolean {
      const active = document.activeElement;
      return (
        el.querySelector<HTMLTextAreaElement>(".editor")?.style.display === "block" ||
        (!!active && el.contains(active) && active.matches(".workout-code, .keywords"))
      );
    }

    function render() {
      suggest?.destroy();
      suggest = null;
      if (!detail) {
        message(el, "Select an activity.");
        return;
      }
      const a = detail.activity;
      const m = detail.metrics;
      const u = ctx.units;
      const stats: [string, string][] = [
        ["Duration", duration(a.duration_s)],
        ["Moving", duration(a.moving_s)],
        ["Distance", distance(a.distance_m, u, 2)],
        ["Ascent", elevation(a.ascent_m, u)],
        ["Speed", speed(m.avg_speed, u, a.sport)],
        ...HEADLINE.filter(([k]) => m[k] !== undefined).map(([k, label, unit]) => [label, metric(m[k], unit, u)] as [string, string]),
        ...cfg.metrics.filter((k) => m[k] !== undefined).map((k) => [k, metric(m[k], "score", u)] as [string, string]),
      ];
      el.innerHTML = `
        <div class="summary">
          <div class="stats">${stats.map(([k, v]) => `<div><span class="muted">${esc(k)}</span><b>${esc(v)}</b></div>`).join("")}</div>
          <div class="session">
            <span>RPE</span>
            <div class="row">
              <select class="rpe" aria-label="RPE">${options(RPES, String(a.rpe ?? ""))}</select>
              ${weightField(a.weight_kg, m.weight, u)}
              <label><input type="checkbox" class="is-test" ${a.is_test ? "checked" : ""}> Test effort</label>
              <span class="muted grow device">${esc(a.device ?? "")}</span>
            </div>
            <span>Zone</span>
            <div class="row">
              <select class="zone" aria-label="Workout zone">${options(zoneOptions(names, a.workout_zone), String(a.workout_zone ?? ""))}</select>
              ${
                a.workout_zone === null && m.suggested_zone
                  ? `<span class="muted">Suggested: ${esc(zoneLabel(m.suggested_zone, names))}</span><button class="use-zone">Use</button>`
                  : ""
              }
            </div>
            <span>Workout</span>
            <input class="workout-code" type="text" aria-label="Workout code" value="${esc(a.workout_code ?? "")}"
              placeholder="The session in one line, e.g. 5x10min Z4 efforts">
            <span>Keywords</span>
            <input class="keywords" type="text" aria-label="Keywords" value="${esc((a.keywords ?? []).join(", "))}"
              placeholder="Comma-separated tags, e.g. Hills, Race, FTP">
            ${
              a.places.length
                ? `<span>Route</span><span class="muted places" title="${esc(a.places.join(" → "))}">${esc(a.places.map(placeName).join(" · "))}</span>`
                : ""
            }
          </div>
          ${aetTest(m, a, u)}
          ${antTest(m, a, u)}
          ${
            a.is_test
              ? `<div class="tests"><b>Test intervals</b> <span class="muted">(add from a lap, or brush a range on the plot)</span>
                 <ul>${detail.test_intervals
                   .map(
                     (t) =>
                       `<li>${duration(t.duration_s)} at ${t.avg_power ? Math.round(t.avg_power) + " W" : "–"}
                        <span class="muted">from ${duration(t.start_s)}</span>
                        <button data-delete="${t.id}">Remove</button></li>`,
                   )
                   .join("")}</ul></div>`
              : ""
          }
          <div class="notes">
            <div class="row"><b class="grow">Notes</b><button class="toggle">Edit</button></div>
            <div class="rendered">${renderMarkdown(a.notes_md) || '<p class="muted">No notes.</p>'}</div>
            <textarea class="editor" rows="8" style="display:none;width:100%">${esc(a.notes_md)}</textarea>
          </div>
        </div>`;
      const q = <T extends Element>(s: string) => el.querySelector<T & HTMLElement>(s)!;
      q<HTMLSelectElement>(".rpe").onchange = (e) => {
        const v = (e.target as HTMLSelectElement).value;
        actions.updateActivity({ rpe: v ? Number(v) : null });
      };
      const saveAet = el.querySelector<HTMLButtonElement>(".save-aet");
      if (saveAet && ctx.activity) {
        const date = ctx.activity.date;
        saveAet.onclick = () =>
          actions.proposeThresholds({
            title: "Save the aerobic threshold",
            detail: `From the steady ${duration(m.aet_duration)} starting at ${duration(m.aet_start)}, with ${m.aet_drift.toFixed(1)} % HR drift. The power and pace are the first half's, at that heart rate.`,
            values: [
              { kind: "aet_hr" as const, value: Math.round(m.aet_hr) },
              ...(m.aet_power !== undefined ? [{ kind: "aet_power" as const, value: Math.round(m.aet_power) }] : []),
              ...(m.aet_speed !== undefined ? [{ kind: "aet_pace" as const, value: m.aet_speed }] : []),
            ],
            sport: a.sport,
            sub_sport: a.sub_sport,
            date,
            source: `aet_test:${a.id}`,
          });
      }
      const saveAnt = el.querySelector<HTMLButtonElement>(".save-ant");
      if (saveAnt && ctx.activity) {
        const date = ctx.activity.date;
        saveAnt.onclick = () =>
          actions.proposeThresholds({
            title: "Save the anaerobic threshold",
            detail: `Uphill Athlete's test: the means over the hardest 30 minutes, from ${duration(m.ant_start)}. AnT power is saved as FTP.`,
            values: [
              { kind: "lthr" as const, value: Math.round(m.ant_hr) },
              ...(m.ant_power !== undefined ? [{ kind: "ftp" as const, value: Math.round(m.ant_power) }] : []),
              ...(m.ant_speed !== undefined && a.sport !== "bike" ? [{ kind: "threshold_pace" as const, value: m.ant_speed }] : []),
            ],
            sport: a.sport,
            sub_sport: a.sub_sport,
            date,
            source: `ant_test:${a.id}`,
          });
      }
      const weight = q<HTMLInputElement>(".weight-kg");
      weight.onchange = () => {
        if (weight.value === weightText(a.weight_kg, u)) return;
        const v = Number(weight.value);
        actions.updateActivity({ weight_kg: weight.value && v > 0 ? toKg(v, u) : null });
      };
      const useZone = el.querySelector<HTMLButtonElement>(".use-zone");
      if (useZone) useZone.onclick = () => actions.updateActivity({ workout_zone: m.suggested_zone });
      q<HTMLSelectElement>(".zone").onchange = (e) => {
        const v = (e.target as HTMLSelectElement).value;
        actions.updateActivity({ workout_zone: v ? Number(v) : null });
      };
      const code = q<HTMLInputElement>(".workout-code");
      code.onchange = () => saveCode(code.value);
      suggest = autocomplete(code, { source: () => actions.workoutCodes(), onpick: saveCode });
      const keywordsEl = q<HTMLInputElement>(".keywords");
      keywordsEl.onchange = () => saveKeywords(keywordsEl.value);
      q<HTMLInputElement>(".is-test").onchange = (e) => actions.updateActivity({ is_test: (e.target as HTMLInputElement).checked });
      el.querySelectorAll<HTMLButtonElement>("button[data-delete]").forEach((b) => {
        b.onclick = () => actions.deleteTestInterval(Number(b.dataset.delete));
      });
      const editor = q<HTMLTextAreaElement>(".editor");
      const rendered = q<HTMLDivElement>(".rendered");
      const toggle = q<HTMLButtonElement>(".toggle");
      toggle.onclick = () => {
        const editing = editor.style.display === "none";
        editor.style.display = editing ? "block" : "none";
        rendered.style.display = editing ? "none" : "block";
        toggle.textContent = editing ? "Done" : "Edit";
        if (!editing) {
          save.flush();
          rendered.innerHTML = renderMarkdown(editor.value) || '<p class="muted">No notes.</p>';
        } else editor.focus();
      };
      editor.oninput = () => save(editor.value);
    }

    const style = document.createElement("style");
    style.textContent = `
      .summary { padding: 8px; overflow: auto; height: 100%; }
      .summary .stats { display: grid; grid-template-columns: repeat(auto-fill, minmax(110px, 1fr)); gap: 6px 12px; }
      .summary .stats div { display: flex; flex-direction: column; }
      .summary .stats b { font-size: calc(15px * var(--font-scale, 1)); font-variant-numeric: tabular-nums; }
      .summary .session { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 6px 10px; align-items: center; margin: 10px 0; }
      .summary .session > span { color: var(--muted); }
      .summary .workout-code, .summary .keywords { width: 100%; }
      .summary .weight { white-space: nowrap; }
      .summary .aet { display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: center; margin: 8px 0; padding: 6px 8px; border: 1px solid var(--border); border-radius: 6px; }
      .summary .aet.found { border-color: var(--accent); background: var(--selection); }
      .summary .weight-kg { width: 6em; }
      .summary .device, .summary .places { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .summary .notes { margin-top: 8px; }`;
    function show() {
      render();
      el.prepend(style);
    }
    const unsub: Unsubscriber = actions.detail.subscribe((d) => {
      // Re-render on a new activity or a server change, but not while the
      // notes or the workout code are being edited, so typing is not
      // interrupted.
      const same = detail?.activity.id === d?.activity.id;
      detail = d;
      if (!(editing() && same)) show();
    });

    return {
      update(d, next) {
        cfg = next;
        names = zoneNames(d);
        if (!editing()) show();
      },
      resize() {},
      destroy() {
        save.flush();
        unsub();
        suggest?.destroy();
        el.innerHTML = "";
      },
    };
  },
};
