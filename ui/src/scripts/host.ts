// Chart scripts: JavaScript files in a watched folder (see
// crates/harrier-service/src/chart_scripts.rs). Each .js file at the top of
// the folder is registered as the chart type "script:<name>"; files in
// subfolders are modules charts import (scripts/modules.ts). When a file is
// saved, every chart depending on it is resolved again and its tiles
// redraw in place (`reload` in plugins/bridge.ts), keeping their data when
// the chart asks for the same data.

import runtimeSource from "./runtime.js?raw";
import { api, errorMessage, onChartScriptChanged } from "../api/client";
import type { ChartScriptChange, RenamedChartScript } from "../api/client";
import { chartType, registerChart, unregisterChart } from "../charts/registry";
import type { AnyChart } from "../charts/types";
import { CHANNEL_COLOURS, CHANNEL_LABELS } from "../charts/util";
import { notify } from "../lib/ask";
import { REQUEST_KINDS } from "../plugins/bridge";
import type { PluginMeta, ScriptInit } from "../plugins/bridge";
import { frameChart, probe } from "../plugins/host";
import type { FrameChartSpec, ScriptState } from "../plugins/host";
import { ModuleError, bundle } from "./modules";

const PREFIX = "script:";

export const scriptChartId = (name: string) => `${PREFIX}${name}`;

/** The script behind a chart type id, if it is one. */
export function scriptName(chartId: string): string | null {
  return chartId.startsWith(PREFIX) ? chartId.slice(PREFIX.length) : null;
}

type Entry = {
  spec: FrameChartSpec;
  state: ScriptState;
  /** The files the chart depends on; null while it cannot be resolved, when any change may fix it. */
  files: Set<string> | null;
  listeners: Set<(state: ScriptState) => void>;
};
const scripts = new Map<string, Entry>();

/** Runs registrations of one script in order, so a save racing a create registers once. */
const queues = new Map<string, Promise<void>>();
function serial(name: string, fn: () => Promise<void>): Promise<void> {
  const next = (queues.get(name) ?? Promise.resolve()).then(fn, fn);
  queues.set(name, next);
  return next;
}

const SCOPES: AnyChart["scope"][] = ["activity", "overview", "both"];

function init(name: string): ScriptInit {
  return { name: `${name}.js`, runtime: runtimeSource, labels: { ...CHANNEL_LABELS }, colours: { ...CHANNEL_COLOURS } };
}

/** The chart's modules and the files they come from, or where resolving them failed. */
async function resolve(name: string): Promise<{ state: ScriptState; files: Set<string> | null }> {
  try {
    const b = await bundle(`${name}.js`, (path) => api.chartScriptsFile(path));
    return { state: { modules: b.modules }, files: new Set(b.files) };
  } catch (e) {
    if (e instanceof ModuleError) return { state: { fault: e.fault }, files: null };
    return { state: { fault: { file: `${name}.js`, line: 0, column: 1, message: errorMessage(e) } }, files: null };
  }
}

/** The script's name, scope and settings, or placeholders while it does not load. */
async function meta(name: string, state: ScriptState): Promise<PluginMeta> {
  const placeholder = { name: `${name}.js`, scope: "both", configSchema: { type: "object", properties: {} }, defaultConfig: {} };
  if (!("modules" in state)) return placeholder;
  try {
    return await probe({ source: "", modules: state.modules }, init(name));
  } catch {
    // Offered everywhere, so its tiles can show the error until it is fixed.
    return placeholder;
  }
}

const scopeOf = (m: PluginMeta): AnyChart["scope"] => (SCOPES.includes(m.scope as AnyChart["scope"]) ? (m.scope as AnyChart["scope"]) : "activity");

/**
 * Resolves a chart and sends its new version to its tiles, then registers
 * it or updates the registered chart's name and settings.
 */
async function refresh(name: string): Promise<void> {
  const { state, files } = await resolve(name);
  const entry = scripts.get(name);
  const chart = chartType(scriptChartId(name));
  if (entry && chart) {
    entry.state = state;
    entry.files = files;
    entry.listeners.forEach((fn) => fn(state));
    const m = await meta(name, state);
    const moved = chart.name !== (m.name || `${name}.js`) || chart.scope !== scopeOf(m);
    Object.assign(chart, {
      name: m.name || `${name}.js`,
      scope: scopeOf(m),
      configSchema: m.configSchema ?? { type: "object", properties: {} },
      defaultConfig: m.defaultConfig ?? {},
    });
    // Renaming or moving to other pages redraws the page grid; edits that
    // keep both do not.
    if (moved) registerChart(chart);
    return;
  }
  const m = await meta(name, state);
  const listeners = new Set<(state: ScriptState) => void>();
  const created: Entry = {
    state,
    files,
    listeners,
    spec: {
      id: scriptChartId(name),
      label: `${name}.js`,
      scope: scopeOf(m),
      // Scripts are the user's own files, so they may read anything.
      requests: [...REQUEST_KINDS],
      source: "",
      meta: m,
      script: {
        init: init(name),
        state: () => created.state,
        onState(fn) {
          listeners.add(fn);
          return () => listeners.delete(fn);
        },
        reportError(fault) {
          api.chartScriptsReportError(name, fault).catch(() => {});
        },
        open(file, line) {
          openChartFile(file, line);
        },
      },
    },
  };
  scripts.set(name, created);
  registerChart(frameChart(created.spec));
}

/** A file of the folder changed: refresh the charts that depend on it. */
async function changed(c: ChartScriptChange): Promise<void> {
  let fresh: string | null = null;
  if (c.name && c.source === null) {
    scripts.delete(c.name);
    unregisterChart(scriptChartId(c.name));
  } else if (c.name && !scripts.has(c.name)) {
    fresh = c.name;
    await serial(c.name, () => refresh(c.name!));
  }
  const affected = [...scripts]
    .filter(([name, e]) => name !== fresh && (name === c.name || e.files === null || e.files.has(c.path)))
    .map(([name]) => name);
  await Promise.all(affected.map((name) => serial(name, () => refresh(name))));
}

/** Registers every chart in the folder, replacing any registered before. */
export async function loadChartScripts(): Promise<void> {
  for (const name of scripts.keys()) unregisterChart(scriptChartId(name));
  scripts.clear();
  for (const s of await api.chartScriptsList()) await serial(s.name, () => refresh(s.name));
}

/** Follows the scripts folder until the returned function is called. */
export function watchChartScripts(): Promise<() => void> {
  return onChartScriptChanged((c) => {
    changed(c).catch((e) => notify(`${c.path}: ${errorMessage(e)}`));
  });
}

/** Opens a file of the scripts folder (a chart is `<name>.js`) in the user's editor. */
export function openChartFile(path: string, line: number | null = null): void {
  api.chartScriptsOpen(path, line).catch((e) => notify(`Could not open ${path}: ${errorMessage(e)}`));
}

export function openChartScript(name: string): void {
  openChartFile(`${name}.js`);
}

/**
 * Writes a new script from the template and registers it, then opens it in
 * the editor or says where it is, as the settings say. Returns its chart id.
 */
export async function createChartScript(title: string): Promise<string> {
  const created = await api.chartScriptsCreate(title);
  const { name, path } = created.script;
  await serial(name, () => refresh(name));
  if (!created.opened) notify(`Created ${path}. Edit it in your editor; every save redraws the chart.`);
  return scriptChartId(name);
}

/**
 * Renames a chart (a copy, or a move as the settings say), registers the
 * result and says what happened. Returns the old and new chart ids.
 */
export async function renameChartScript(name: string, title: string): Promise<RenamedChartScript & { from: string; to: string }> {
  const renamed = await api.chartScriptsRename(name, title);
  const next = renamed.script.name;
  if (renamed.moved && next !== name) {
    scripts.delete(name);
    unregisterChart(scriptChartId(name));
  }
  await serial(next, () => refresh(next));
  const what = renamed.moved ? `Renamed ${name}.js to ${next}.js; pages using it now use the new file.` : `Copied ${name}.js to ${next}.js; this tile now uses the copy.`;
  const named = renamed.named ? "" : ` Its \`name:\` line was not found, so change the name in the file.`;
  notify(what + named);
  return { ...renamed, from: scriptChartId(name), to: scriptChartId(next) };
}
