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

export type HostMessage =
  | { type: "init"; source: string; config: unknown; context: ContextSnapshot; mount: boolean }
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
  | { type: "error"; message: unknown };

/** Narrows an untrusted message from an iframe; `null` when malformed. */
export function parsePluginMessage(data: unknown): PluginMessage | null {
  if (typeof data !== "object" || data === null || !("type" in data)) return null;
  const m = data as Record<string, unknown>;
  switch (m.type) {
    case "boot":
      return { type: "boot" };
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

/** The iframe's bootstrap: loads the plugin module from a blob URL and
 * runs it against a context proxied over postMessage. */
export const BOOTSTRAP = `(() => {
  let chart = null, instance = null, config = null, snapshot = null, seq = 0, renderSeq = 0;
  const pending = new Map();
  const values = { hover: null, selection: null };
  const subs = { hover: new Set(), selection: new Set() };
  const post = (m) => parent.postMessage(m, "*");
  const store = (key) => ({ subscribe(fn) { fn(values[key]); subs[key].add(fn); return () => subs[key].delete(fn); } });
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
  async function render() {
    const mine = ++renderSeq;
    const ctx = context();
    const data = await fetchData(chart.requests(config, ctx));
    if (mine !== renderSeq) return;
    if (instance) instance.update(data, config);
    else instance = chart.mount(document.getElementById("root"), data, config, ctx);
    instance.resize(innerWidth, innerHeight);
  }
  addEventListener("message", async (event) => {
    if (event.source !== parent) return;
    const m = event.data;
    try {
      if (m.type === "init") {
        snapshot = m.context;
        const url = URL.createObjectURL(new Blob([m.source], { type: "text/javascript" }));
        chart = (await import(url)).default;
        config = Object.assign({}, chart.defaultConfig, m.config);
        post({ type: "ready", meta: { name: chart.name, configSchema: chart.configSchema, defaultConfig: chart.defaultConfig, scope: chart.scope } });
        if (m.mount) await render();
      } else if (m.type === "update") {
        snapshot = m.context;
        config = Object.assign({}, chart.defaultConfig, m.config);
        await render();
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
      post({ type: "error", message: String((err && err.message) || err) });
    }
  });
  post({ type: "boot" });
})();`;

/** The iframe document: a CSP that blocks network access, the theme
 * variables, the host's d3, and the bootstrap. */
export function srcdoc(themeCss: string, d3Source: string): string {
  const csp = "default-src 'none'; script-src 'unsafe-inline' blob:; style-src 'unsafe-inline'; img-src data: blob:";
  // Keep "</script" out of inlined code.
  const safe = (s: string) => s.replace(/<\/script/gi, "<\\/script");
  return `<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${csp}">
<style>:root{${themeCss}} html,body{margin:0;height:100%;overflow:hidden;background:transparent;color:var(--fg);font:calc(12px * var(--font-scale, 1)) var(--font)} #root{position:absolute;inset:0}</style>
<script>${safe(d3Source)}</script>
<script>${safe(BOOTSTRAP)}</script>
</head><body><div id="root"></div></body></html>`;
}
