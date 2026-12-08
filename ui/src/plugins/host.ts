// Runs charts in sandboxed iframes (scripts only, no same-origin, no
// network): plugins, registered as "plugin:<id>", and chart scripts (see
// scripts/host.ts), which share `frameChart`.

import d3Source from "virtual:d3-source";
import { api } from "../api/client";
import type { PluginRecord } from "../api/client";
import { registerChart, unregisterChart } from "../charts/registry";
import type { AnyChart, ChartContext, ChartInstance, JSONSchema } from "../charts/types";
import { plain } from "../layout/page";
import { checkRequests, isNumber, isRange, parsePluginMessage, PLUGIN_API, srcdoc } from "./bridge";
import type { ContextSnapshot, HostMessage, PluginMeta, ScriptInit } from "./bridge";

const THEME_VARS = ["--bg", "--panel", "--panel-2", "--fg", "--muted", "--border", "--accent", "--grid", "--hover-line", "--selection", "--font", "--font-scale"];

/** The app's theme variables and colour scheme, for a frame's `:root`. */
function themeCss(): string {
  const style = getComputedStyle(document.documentElement);
  const vars = THEME_VARS.map((v) => `${v}:${style.getPropertyValue(v).trim()}`);
  // Without the page's scheme, WebKit paints the frame an opaque light
  // background in dark mode.
  const scheme = style.getPropertyValue("color-scheme").trim() || "light dark";
  return [...vars, `color-scheme:${scheme}`].join(";");
}

function snapshot(ctx: ChartContext): ContextSnapshot {
  return {
    units: ctx.units,
    theme: ctx.theme,
    xAxis: ctx.xAxis,
    activity: plain(ctx.activity),
    range: plain(ctx.range),
    season: ctx.season,
    apiVersion: PLUGIN_API,
  };
}

function frame(): HTMLIFrameElement {
  const f = document.createElement("iframe");
  f.setAttribute("sandbox", "allow-scripts");
  f.setAttribute("referrerpolicy", "no-referrer");
  f.style.border = "0";
  f.style.width = "100%";
  f.style.height = "100%";
  f.style.display = "block";
  f.srcdoc = srcdoc(themeCss(), d3Source);
  return f;
}

/** Loads a chart in a hidden frame to read its name and config schema. */
export function probe(source: string, script?: ScriptInit, timeoutMs = 5000): Promise<PluginMeta> {
  return new Promise((resolve, reject) => {
    const f = frame();
    f.style.display = "none";
    const done = (fn: () => void) => {
      clearTimeout(timer);
      window.removeEventListener("message", onMessage);
      f.remove();
      fn();
    };
    const onMessage = (e: MessageEvent) => {
      if (e.source !== f.contentWindow) return;
      const m = parsePluginMessage(e.data);
      if (m?.type === "boot") {
        const init: HostMessage = { type: "init", source, config: {}, context: { units: "metric", theme: "light", xAxis: "time", activity: null, range: null, season: null, apiVersion: PLUGIN_API }, mount: false, ...script };
        f.contentWindow?.postMessage(init, "*");
      } else if (m?.type === "ready") done(() => resolve(m.meta));
      else if (m?.type === "error") done(() => reject(new Error(errorText(m, script?.name))));
    };
    const timer = setTimeout(() => done(() => reject(new Error("the plugin did not load in time"))), timeoutMs);
    window.addEventListener("message", onMessage);
    document.body.appendChild(f);
  });
}

/** An error message from a frame, with its place in `file` when known. */
function errorText(m: { message: unknown; line?: unknown; column?: unknown }, file?: string): string {
  const at = file && isNumber(m.line) ? `${file}:${m.line}:${isNumber(m.column) ? m.column : 1}: ` : "";
  return at + String(m.message);
}

/** Hooks a chart script's tiles into its file: new sources, errors, opening. */
export type ScriptHooks = {
  init: ScriptInit;
  /** Calls `fn` with each new source; returns an unsubscriber. */
  onSource(fn: (source: string) => void): () => void;
  /** An error at a place in the file, or null once it draws again. */
  reportError(error: { line: number; column: number; message: string } | null): void;
  /** Opens the file in the user's editor, at `line`. */
  open(line: number | null): void;
};

export type FrameChartSpec = {
  id: string;
  /** Shown before error messages. */
  label: string;
  scope: AnyChart["scope"];
  /** Request kinds the chart may make. */
  requests: string[];
  source: string;
  meta: PluginMeta;
  script?: ScriptHooks;
};

/** A chart type whose work happens inside a sandboxed iframe. */
export function frameChart(spec: FrameChartSpec): AnyChart {
  const allowed = { requests: spec.requests };
  return {
    id: spec.id,
    name: spec.meta.name || spec.label,
    scope: spec.scope,
    configSchema: (spec.meta.configSchema ?? { type: "object", properties: {} }) as JSONSchema,
    defaultConfig: spec.meta.defaultConfig ?? {},
    // The chart asks for data from inside its frame.
    requests: () => [],
    mount(el, _data, config, ctx): ChartInstance<unknown> {
      el.innerHTML = "";
      const f = frame();
      el.appendChild(f);
      let cfg = config;
      let source = spec.source;
      let failed = false;
      const send = (m: HostMessage) => f.contentWindow?.postMessage(m, "*");
      const error = document.createElement(spec.script ? "button" : "p");
      error.className = "error frame-error";
      error.style.cssText = `position:absolute;top:0;left:8px;right:8px;margin:4px;text-align:left;white-space:pre-wrap;${spec.script ? "" : "pointer-events:none"}`;
      let errorLine: number | null = null;
      if (spec.script) {
        error.title = "Open in the editor";
        error.onclick = () => spec.script?.open(errorLine);
      }

      const onMessage = async (e: MessageEvent) => {
        if (e.source !== f.contentWindow) return;
        const m = parsePluginMessage(e.data);
        if (!m) return;
        switch (m.type) {
          case "boot":
            send({ type: "init", source, config: plain(cfg), context: snapshot(ctx), mount: true, ...spec.script?.init });
            break;
          case "requests": {
            const checked = checkRequests(allowed, m.requests);
            if (typeof checked === "string") {
              send({ type: "data", id: m.id, error: checked });
              break;
            }
            try {
              send({ type: "data", id: m.id, results: await ctx.fetch(checked) });
            } catch (err) {
              send({ type: "data", id: m.id, error: String(err) });
            }
            break;
          }
          case "hover":
            if (m.x === null || isNumber(m.x)) ctx.setHover(m.x);
            break;
          case "selection":
            if (isRange(m.range)) ctx.setSelection(m.range);
            break;
          case "open-activity":
            if (isNumber(m.id)) ctx.openActivity(m.id);
            break;
          case "drawn":
            error.remove();
            if (failed) spec.script?.reportError(null);
            failed = false;
            break;
          case "error": {
            errorLine = isNumber(m.line) ? m.line : null;
            error.textContent = spec.script ? errorText(m, spec.script.init.name) : `${spec.label}: ${String(m.message)}`;
            el.appendChild(error);
            failed = true;
            spec.script?.reportError({ line: errorLine ?? 1, column: isNumber(m.column) ? m.column : 1, message: String(m.message) });
            break;
          }
        }
      };
      window.addEventListener("message", onMessage);
      const unsubs = [
        ctx.hover.subscribe((x) => send({ type: "hover", x })),
        ctx.selection.subscribe((range) => send({ type: "selection", range })),
        spec.script?.onSource((next) => {
          source = next;
          send({ type: "reload", source });
        }) ?? (() => {}),
      ];
      return {
        update(_d, next) {
          cfg = next;
          send({ type: "update", config: plain(cfg), context: snapshot(ctx) });
        },
        resize(width, height) {
          send({ type: "resize", width, height });
        },
        destroy() {
          window.removeEventListener("message", onMessage);
          unsubs.forEach((u) => u());
          f.remove();
        },
      };
    },
  };
}

/** A plugin as a chart type, limited to the request kinds its manifest declares. */
function pluginChart(record: PluginRecord, source: string, meta: PluginMeta): AnyChart {
  const manifest = record.manifest;
  return frameChart({
    id: `plugin:${manifest.id}`,
    label: manifest.name,
    scope: manifest.scope as AnyChart["scope"],
    requests: manifest.requests ?? [],
    source,
    meta,
  });
}

const loaded = new Set<string>();

/** (Re)loads every enabled plugin. Returns load errors by plugin id. */
export async function loadPlugins(): Promise<Record<string, string>> {
  const failures: Record<string, string> = {};
  for (const id of loaded) unregisterChart(`plugin:${id}`);
  loaded.clear();
  for (const record of await api.pluginsList()) {
    if (!record.enabled) continue;
    try {
      const source = await api.pluginsSource(record.manifest.id);
      const meta = await probe(source);
      registerChart(pluginChart(record, source, meta));
      loaded.add(record.manifest.id);
    } catch (e) {
      failures[record.manifest.id] = e instanceof Error ? e.message : String(e);
    }
  }
  return failures;
}
