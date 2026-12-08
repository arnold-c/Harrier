// Chart scripts: JavaScript files in a watched folder (see
// crates/harrier-service/src/chart_scripts.rs), each registered as the chart
// type "script:<name>". When a file is saved, its tiles get the new source
// and redraw in place (`reload` in plugins/bridge.ts), keeping their data
// when the script asks for the same data.

import runtimeSource from "./runtime.js?raw";
import { api, errorMessage, onChartScriptChanged } from "../api/client";
import { chartType, registerChart, unregisterChart } from "../charts/registry";
import type { AnyChart } from "../charts/types";
import { CHANNEL_COLOURS, CHANNEL_LABELS } from "../charts/util";
import { notify } from "../lib/ask";
import { REQUEST_KINDS } from "../plugins/bridge";
import type { PluginMeta, ScriptInit } from "../plugins/bridge";
import { frameChart, probe } from "../plugins/host";
import type { FrameChartSpec } from "../plugins/host";

const PREFIX = "script:";

export const scriptChartId = (name: string) => `${PREFIX}${name}`;

/** The script behind a chart type id, if it is one. */
export function scriptName(chartId: string): string | null {
  return chartId.startsWith(PREFIX) ? chartId.slice(PREFIX.length) : null;
}

type Entry = { spec: FrameChartSpec; listeners: Set<(source: string) => void> };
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

/** The script's name, scope and settings, or placeholders while it does not load. */
async function meta(name: string, source: string): Promise<PluginMeta> {
  try {
    return await probe(source, init(name));
  } catch {
    // Offered everywhere, so its tiles can show the error until it is fixed.
    return { name: `${name}.js`, scope: "both", configSchema: { type: "object", properties: {} }, defaultConfig: {} };
  }
}

const scopeOf = (m: PluginMeta): AnyChart["scope"] => (SCOPES.includes(m.scope as AnyChart["scope"]) ? (m.scope as AnyChart["scope"]) : "activity");

/** Registers a script, or updates the registered one's name and settings. */
async function register(name: string, source: string): Promise<void> {
  const m = await meta(name, source);
  const entry = scripts.get(name);
  const chart = chartType(scriptChartId(name));
  if (entry && chart) {
    entry.spec.source = source;
    const moved = chart.name !== m.name || chart.scope !== scopeOf(m);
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
  const listeners = new Set<(source: string) => void>();
  const spec: FrameChartSpec = {
    id: scriptChartId(name),
    label: `${name}.js`,
    scope: scopeOf(m),
    // Scripts are the user's own files, so they may read anything.
    requests: [...REQUEST_KINDS],
    source,
    meta: m,
    script: {
      init: init(name),
      onSource(fn) {
        listeners.add(fn);
        return () => listeners.delete(fn);
      },
      reportError(error) {
        api.chartScriptsReportError(name, error).catch(() => {});
      },
      open(line) {
        openChartScript(name, line);
      },
    },
  };
  scripts.set(name, { spec, listeners });
  registerChart(frameChart(spec));
}

/** A script was saved or deleted: redraw its tiles at once, then update its settings. */
async function changed(name: string, source: string | null): Promise<void> {
  const entry = scripts.get(name);
  if (source === null) {
    scripts.delete(name);
    unregisterChart(scriptChartId(name));
    return;
  }
  if (entry) {
    entry.spec.source = source;
    entry.listeners.forEach((fn) => fn(source));
  }
  await serial(name, () => register(name, source));
}

/** Registers every script in the folder, replacing any registered before. */
export async function loadChartScripts(): Promise<void> {
  for (const name of scripts.keys()) unregisterChart(scriptChartId(name));
  scripts.clear();
  for (const s of await api.chartScriptsList()) {
    const source = await api.chartScriptsSource(s.name);
    await serial(s.name, () => register(s.name, source));
  }
}

/** Follows the scripts folder until the returned function is called. */
export function watchChartScripts(): Promise<() => void> {
  return onChartScriptChanged((c) => {
    changed(c.name, c.source).catch((e) => notify(`${c.name}.js: ${errorMessage(e)}`));
  });
}

export function openChartScript(name: string, line: number | null = null): void {
  api.chartScriptsOpen(name, line).catch((e) => notify(`Could not open ${name}.js: ${errorMessage(e)}`));
}

/**
 * Writes a new script from the template and registers it, then opens it in
 * the editor or says where it is, as the settings say. Returns its chart id.
 */
export async function createChartScript(title: string): Promise<string> {
  const created = await api.chartScriptsCreate(title);
  const { name, path } = created.script;
  const source = await api.chartScriptsSource(name);
  await serial(name, () => register(name, source));
  if (!created.opened) notify(`Created ${path}. Edit it in your editor; every save redraws the chart.`);
  return scriptChartId(name);
}
