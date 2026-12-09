// The postMessage protocol between the host and a sandboxed plugin iframe.
// Plugins only declare data requests and receive results; requests are
// checked against the kinds the manifest declares. Requests are read-only.

import type { DataRequest, PluginManifest } from "../api/bindings";

export const PLUGIN_API = 1;

/** Data request kinds that exist; mirrors harrier-service plugins.rs. */
export const REQUEST_KINDS = [
  "streams",
  "metric-series",
  "activities",
  "pmc",
  "mean-max",
  "cp-fit",
  "sets",
  "strength-progress",
  "body-metrics",
  "zones",
  "annotations",
  "laps",
  "route",
  "segment-efforts",
  "activity-efforts",
  "segment",
  "stream-info",
  "activity-zones",
] as const;

/** What the plugin sees of the context; plain data only. */
export type ContextSnapshot = {
  units: string;
  theme: string;
  xAxis: string;
  activity: { id: number; sport: string; date: string } | null;
  range: { from: string; to: string } | null;
  season: number | null;
  apiVersion: number;
};

/** A place in a file of the scripts folder, and what went wrong there. */
export type Fault = { file: string; line: number; column: number; message: string };

/** A chart script's module, its imports tokenised (see scripts/modules.ts). */
export type FrameModule = { token: string; path: string; source: string };

/** Extra `init` fields for chart scripts: the chart's file (for error
 * locations), the runtime's source, and channel labels and colours for
 * the helpers. */
export type ScriptInit = { name: string; runtime: string; labels: Record<string, string>; colours: Record<string, string> };

/**
 * `init` loads a plugin from `source`, or a chart script from `modules`
 * (dependencies first, the chart last; empty while it cannot be
 * resolved). `reload` swaps in a script's new modules.
 */
export type HostMessage =
  | ({ type: "init"; source: string; modules?: FrameModule[]; config: unknown; context: ContextSnapshot; mount: boolean } & Partial<ScriptInit>)
  | { type: "reload"; modules: FrameModule[] }
  | { type: "update"; config: unknown; context: ContextSnapshot }
  | { type: "resize"; width: number; height: number }
  | { type: "data"; id: number; results?: unknown[]; error?: string }
  | { type: "hover"; x: number | null }
  | { type: "selection"; range: [number, number] | null };

export type PluginMeta = { name: string; configSchema: unknown; defaultConfig: unknown; scope: string };

export type PluginMessage =
  | { type: "boot" }
  | { type: "ready"; meta: PluginMeta }
  | { type: "requests"; id: number; requests: unknown }
  | { type: "hover"; x: unknown }
  | { type: "selection"; range: unknown }
  | { type: "open-activity"; id: unknown }
  | { type: "drawn" }
  | { type: "error"; message: unknown; file?: unknown; line?: unknown; column?: unknown };

/** Narrows an untrusted message from an iframe; `null` when malformed. */
export function parsePluginMessage(data: unknown): PluginMessage | null {
  if (typeof data !== "object" || data === null || !("type" in data)) return null;
  const m = data as Record<string, unknown>;
  switch (m.type) {
    case "boot":
      return { type: "boot" };
    case "drawn":
      return { type: "drawn" };
    case "ready":
      return typeof m.meta === "object" && m.meta !== null ? (m as PluginMessage) : null;
    case "requests":
      return typeof m.id === "number" ? (m as PluginMessage) : null;
    case "hover":
    case "selection":
    case "open-activity":
    case "error":
      return m as PluginMessage;
    default:
      return null;
  }
}

/**
 * Checks a plugin's requests: a list of objects whose kind is known and
 * declared in the manifest. Returns the requests or an error message.
 */
export function checkRequests(manifest: Pick<PluginManifest, "requests">, requests: unknown): DataRequest[] | string {
  if (!Array.isArray(requests)) return "requests must be a list";
  if (requests.length > 50) return "too many requests in one batch";
  for (const r of requests) {
    if (typeof r !== "object" || r === null || typeof (r as { kind?: unknown }).kind !== "string") {
      return "each request needs a kind";
    }
    const kind = (r as { kind: string }).kind;
    if (!(REQUEST_KINDS as readonly string[]).includes(kind)) return `unknown request kind ${kind}`;
    if (!(manifest.requests ?? []).includes(kind)) return `the manifest does not declare ${kind}`;
  }
  return requests as DataRequest[];
}

export function isNumber(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v);
}

export function isRange(v: unknown): v is [number, number] | null {
  return v === null || (Array.isArray(v) && v.length === 2 && isNumber(v[0]) && isNumber(v[1]));
}

/** The iframe's bootstrap: loads the chart module from a blob URL and
 * runs it against a context proxied over postMessage. With the script
 * runtime, a chart script's modules are linked to blob URLs (with "d3"
 * as a module), a default export with `draw` is adapted to a chart type,
 * and `reload` swaps in a new version, reusing the data when its requests
 * are unchanged. Each mount gets its own holder, which replaces the shown
 * one only once it mounted. */
export const BOOTSTRAP = `(() => {
  let chart = null, instance = null, mounted = null, holder = null, config = null, snapshot = null;
  let rt = null, h = null, d3url = null, name = "chart.js", files = [], lastRequests = null, lastData = null;
  let seq = 0, renderSeq = 0;
  const pending = new Map();
  const values = { hover: null, selection: null };
  const subs = { hover: new Set(), selection: new Set() };
  const post = (m) => parent.postMessage(m, "*");
  const store = (key) => ({ subscribe(fn) { fn(values[key]); subs[key].add(fn); return () => subs[key].delete(fn); } });
  const blob = (text) => URL.createObjectURL(new Blob([text], { type: "text/javascript" }));
  function fetchData(requests) {
    const id = ++seq;
    post({ type: "requests", id, requests });
    return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
  }
  function context() {
    return Object.assign({}, snapshot, {
      hover: store("hover"),
      selection: store("selection"),
      setHover: (x) => post({ type: "hover", x }),
      setSelection: (range) => post({ type: "selection", range }),
      setXAxis: () => {},
      openActivity: (id) => post({ type: "open-activity", id }),
      fetch: fetchData,
    });
  }
  async function load(m) {
    let url;
    if (m.modules && rt) {
      if (!d3url) d3url = blob(rt.d3Module(globalThis.d3));
      files = rt.linkModules(m.modules, blob, { [rt.D3_TOKEN]: d3url });
      url = files[files.length - 1][0];
      files = files.concat(files.map(([, path]) => [path, path]));
    } else {
      url = blob(m.source + "\\n//# sourceURL=" + name);
      files = [[url, name], [name, name]];
    }
    const def = (await import(url)).default;
    if (rt && def && typeof def.draw === "function" && typeof def.mount !== "function") return rt.fromScript(def, h);
    return def;
  }
  const meta = () => ({ name: chart.name, configSchema: chart.configSchema, defaultConfig: chart.defaultConfig, scope: chart.scope });
  async function render(reuse) {
    const mine = ++renderSeq;
    const ctx = context();
    const requests = chart.requests(config, ctx);
    const data = reuse && lastData && rt && rt.sameRequests(requests, lastRequests) ? lastData : await fetchData(requests);
    if (mine !== renderSeq) return;
    lastRequests = requests;
    lastData = data;
    if (instance && mounted === chart) {
      instance.update(data, config);
    } else {
      const next = document.createElement("div");
      next.style.cssText = "position:absolute;inset:0";
      document.getElementById("root").appendChild(next);
      let made;
      try {
        made = chart.mount(next, data, config, ctx);
      } catch (err) {
        next.remove();
        throw err;
      }
      if (instance) instance.destroy();
      if (holder) holder.remove();
      instance = made;
      mounted = chart;
      holder = next;
    }
    instance.resize(innerWidth, innerHeight);
    post({ type: "drawn" });
  }
  addEventListener("message", async (event) => {
    if (event.source !== parent) return;
    const m = event.data;
    try {
      if (m.type === "init") {
        snapshot = m.context;
        if (m.name) name = m.name;
        if (m.runtime) {
          rt = await import(blob(m.runtime));
          h = rt.makeHelpers(m.labels || {}, m.colours || {});
        }
        config = Object.assign({}, m.config);
        // A script that cannot be resolved loads once a reload brings it.
        if (m.modules && m.modules.length === 0) return;
        chart = await load(m);
        config = Object.assign({}, chart.defaultConfig, m.config);
        post({ type: "ready", meta: meta() });
        if (m.mount) await render(false);
      } else if (m.type === "reload") {
        const oldDefaults = (chart && chart.defaultConfig) || {};
        chart = await load(m);
        config = rt ? rt.rebaseConfig(config || {}, oldDefaults, chart.defaultConfig || {}) : Object.assign({}, chart.defaultConfig, config);
        post({ type: "ready", meta: meta() });
        await render(true);
      } else if (m.type === "update") {
        snapshot = m.context;
        // A script that has not loaded yet draws once a reload fixes it.
        if (!chart) {
          config = Object.assign({}, m.config);
          return;
        }
        config = Object.assign({}, chart.defaultConfig, m.config);
        await render(false);
      } else if (m.type === "resize") {
        if (instance) instance.resize(m.width, m.height);
      } else if (m.type === "data") {
        const p = pending.get(m.id);
        pending.delete(m.id);
        if (p) m.error ? p.reject(new Error(m.error)) : p.resolve(m.results);
      } else if (m.type === "hover" || m.type === "selection") {
        const key = m.type;
        values[key] = m.type === "hover" ? m.x : m.range;
        subs[key].forEach((fn) => fn(values[key]));
      }
    } catch (err) {
      const at = rt ? rt.errorLocation(err, files) : null;
      post(Object.assign({ type: "error", message: String((err && err.message) || err) }, at || {}));
    }
  });
  post({ type: "boot" });
})();`;

/** Axes and grids styled like the built-in charts' (`.chart` in
 * styles.css), for d3's axis generators. */
export const FRAME_CHART_CSS =
  ".tick text{fill:var(--muted);font-size:calc(10px * var(--font-scale, 1))} .domain,.tick line{stroke:var(--border)} .grid line{stroke:var(--grid)}";

/** The iframe document: a CSP that blocks network access, the theme
 * variables (which must include the app's `color-scheme`: a frame whose
 * scheme differs from the page's gets an opaque, light canvas), chart
 * styles, the host's d3, and the bootstrap. */
export function srcdoc(themeCss: string, d3Source: string): string {
  const csp = "default-src 'none'; script-src 'unsafe-inline' blob:; style-src 'unsafe-inline'; img-src data: blob:";
  // Keep "</script" out of inlined code.
  const safe = (s: string) => s.replace(/<\/script/gi, "<\\/script");
  return `<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<style>:root{${themeCss}} html,body{margin:0;height:100%;overflow:hidden;background:transparent;color:var(--fg);font:calc(12px * var(--font-scale, 1)) var(--font)} #root{position:absolute;inset:0} ${FRAME_CHART_CSS}</style>
<script>${safe(d3Source)}</script>
<script>${safe(BOOTSTRAP)}</script>
</head><body><div id="root"></div></body></html>`;
}
