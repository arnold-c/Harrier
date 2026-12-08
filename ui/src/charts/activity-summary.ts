// Summary page tile: headline numbers, RPE, test marking, test intervals and
// the Markdown notes field (saved as you type). Uses host actions, so it is
// built-in only.

import type { Unsubscriber } from "svelte/store";
import type { ActivityDetail, MetricInfo } from "../api/bindings";
import { debounce, renderMarkdown } from "../lib/markdown";
import { distance, duration, elevation, metric, speed } from "../lib/format";
import type { ChartType, HostActions } from "./types";
import { message } from "./util";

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
  ["np_wkg", "NP/kg", "watts_per_kg"],
  ["avg_cadence", "Cadence", "rpm"],
  ["session_rpe_load", "sRPE load", "score"],
  ["tonnage", "Tonnage", "kilograms"],
  ["hard_sets", "Hard sets", "count"],
  ["weight", "Weight used", "kilograms"],
];

function esc(s: string): string {
  return s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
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
  requests: () => [],

  mount(el, _data, config, ctx) {
    let cfg = config;
    let detail: ActivityDetail | null = null;
    if (!ctx.actions) {
      message(el, "The summary is only available as a built-in tile.");
      return { update() {}, resize() {}, destroy() {} };
    }
    const actions: HostActions = ctx.actions;
    const save = debounce((notes: string) => actions.updateActivity({ notes_md: notes }), 600);

    function render() {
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
          <div class="row controls">
            <label>RPE <select class="rpe">${["", ...Array.from({ length: 10 }, (_, i) => String(i + 1))]
              .map((v) => `<option value="${v}" ${String(a.rpe ?? "") === v ? "selected" : ""}>${v || "–"}</option>`)
              .join("")}</select></label>
            <label><input type="checkbox" class="is-test" ${a.is_test ? "checked" : ""}> Test effort</label>
            <span class="muted grow">${esc(a.device ?? "")}</span>
          </div>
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
      .summary .controls { margin: 10px 0; }
      .summary .notes { margin-top: 8px; }`;
    const unsub: Unsubscriber = actions.detail.subscribe((d) => {
      // Re-render on a new activity or a server change, but not while the
      // notes editor is open, so typing is not interrupted.
      const editing = el.querySelector<HTMLTextAreaElement>(".editor")?.style.display === "block";
      const same = detail?.activity.id === d?.activity.id;
      detail = d;
      if (!(editing && same)) {
        render();
        el.prepend(style);
      }
    });

    return {
      update(_d, next) {
        cfg = next;
        render();
        el.prepend(style);
      },
      resize() {},
      destroy() {
        save.flush();
        unsub();
        el.innerHTML = "";
      },
    };
  },
};
