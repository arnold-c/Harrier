// Runs chart plugins in sandboxed iframes (scripts only, no same-origin,
// no network) and registers each as a chart type "plugin:<id>".

import d3Source from "d3-umd-source?raw";
import { api } from "../api/client";
import type { PluginRecord } from "../api/client";
import { registerChart, unregisterChart } from "../charts/registry";
import type { AnyChart, ChartContext, ChartInstance, JSONSchema } from "../charts/types";
import { plain } from "../layout/page";
import { checkRequests, isNumber, isRange, parsePluginMessage, PLUGIN_API, srcdoc } from "./bridge";
import type { ContextSnapshot, HostMessage, PluginMeta } from "./bridge";

const THEME_VARS = ["--bg", "--panel", "--panel-2", "--fg", "--muted", "--border", "--accent", "--grid", "--hover-line", "--selection", "--font", "--font-scale"];

function themeCss(): string {
  const style = getComputedStyle(document.documentElement);
  return THEME_VARS.map((v) => `${v}:${style.getPropertyValue(v).trim()}`).join(";");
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

/** Loads the plugin in a hidden frame to read its name and config schema. */
function probe(source: string, timeoutMs = 5000): Promise<PluginMeta> {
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
        const init: HostMessage = { type: "init", source, config: {}, context: { units: "metric", theme: "light", xAxis: "time", activity: null, range: null, season: null, apiVersion: PLUGIN_API }, mount: false };
        f.contentWindow?.postMessage(init, "*");
      } else if (m?.type === "ready") done(() => resolve(m.meta));
      else if (m?.type === "error") done(() => reject(new Error(String(m.message))));
    };
    const timer = setTimeout(() => done(() => reject(new Error("the plugin did not load in time"))), timeoutMs);
    window.addEventListener("message", onMessage);
    document.body.appendChild(f);
  });
}

/** A chart type whose work happens inside a sandboxed iframe. */
function pluginChart(record: PluginRecord, source: string, meta: PluginMeta): AnyChart {
  const manifest = record.manifest;
  return {
    id: `plugin:${manifest.id}`,
    name: meta.name || manifest.name,
    scope: manifest.scope as AnyChart["scope"],
    configSchema: (meta.configSchema ?? { type: "object", properties: {} }) as JSONSchema,
    defaultConfig: meta.defaultConfig ?? {},
    // The plugin asks for data from inside its frame.
    requests: () => [],
    mount(el, _data, config, ctx): ChartInstance<unknown> {
      el.innerHTML = "";
      const f = frame();
      el.appendChild(f);
      let cfg = config;
      const send = (m: HostMessage) => f.contentWindow?.postMessage(m, "*");
      const error = document.createElement("p");
      error.className = "error";
      error.style.cssText = "position:absolute;top:0;left:8px;margin:4px;pointer-events:none";

      const onMessage = async (e: MessageEvent) => {
        if (e.source !== f.contentWindow) return;
        const m = parsePluginMessage(e.data);
        if (!m) return;
        switch (m.type) {
          case "boot":
            send({ type: "init", source, config: plain(cfg), context: snapshot(ctx), mount: true });
            break;
          case "requests": {
            const checked = checkRequests(manifest, m.requests);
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
          case "error":
            error.textContent = `${manifest.name}: ${String(m.message)}`;
            el.appendChild(error);
            break;
        }
      };
      window.addEventListener("message", onMessage);
      const unsubs = [
        ctx.hover.subscribe((x) => send({ type: "hover", x })),
        ctx.selection.subscribe((range) => send({ type: "selection", range })),
      ];
      return {
        update(_d, next) {
          cfg = next;
          error.remove();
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
