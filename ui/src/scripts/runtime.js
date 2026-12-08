// The chart-script runtime. Its source is loaded into every sandboxed chart
// frame (see plugins/bridge.ts), and the host imports the parts both sides
// share. So it is plain JavaScript with no imports; inside the frame, d3 is
// a global. Types: runtime.d.ts. What scripts see: the Chart and Helpers
// types in crates/harrier-service/src/chart_scripts/harrier.d.ts.

/** Colours for fields, picked by key so a field keeps its colour (d3's Tableau10). */
export const FIELD_COLOURS = ["#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7", "#9c755f", "#bab0ab"];

/** A field's key made readable: "stance_time" → "Stance time". */
export function fieldLabel(key) {
  const words = String(key).replace(/_/g, " ").trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function fieldColour(key) {
  let h = 0;
  for (let i = 0; i < key.length; i++) h = (h * 31 + key.charCodeAt(i)) >>> 0;
  return FIELD_COLOURS[h % FIELD_COLOURS.length];
}

/** The settings form for a script: a field per string, number or boolean setting. */
export function settingsSchema(settings = {}, hints = {}) {
  const properties = {};
  for (const [key, value] of Object.entries(settings ?? {})) {
    const type = { boolean: "boolean", number: "number", string: "string" }[typeof value];
    if (!type) continue;
    const hint = hints?.[key] ?? {};
    properties[key] = { type, title: hint.title ?? fieldLabel(key) };
    if (Array.isArray(hint.enum)) Object.assign(properties[key], { enum: hint.enum, enumTitles: hint.enumTitles });
  }
  return { type: "object", properties };
}

/** Requests are plain JSON, so equal text means equal requests. */
export function sameRequests(a, b) {
  return JSON.stringify(a) === JSON.stringify(b);
}

/**
 * Carries settings over a change of defaults: a setting still at its old
 * default takes the new default, one the user changed is kept.
 */
export function rebaseConfig(config, oldDefaults, newDefaults) {
  const out = { ...newDefaults };
  for (const [key, value] of Object.entries(config ?? {})) {
    const atDefault = key in (oldDefaults ?? {}) && sameRequests(value, oldDefaults[key]);
    if (!atDefault) out[key] = value;
  }
  return out;
}

/**
 * Where an error happened in the module loaded as one of `names` (its blob
 * URL or file name): WebKit's `line` and `column`, else the stack.
 */
export function errorLocation(err, names) {
  if (!err || typeof err !== "object") return null;
  if (names.includes(err.sourceURL) && Number.isFinite(err.line)) {
    return { line: err.line, column: Number.isFinite(err.column) ? err.column : 1 };
  }
  for (const frame of String(err.stack ?? "").split("\n")) {
    for (const name of names) {
      const at = frame.indexOf(name);
      if (at < 0) continue;
      const m = /^:(\d+):(\d+)/.exec(frame.slice(at + name.length));
      if (m) return { line: Number(m[1]), column: Number(m[2]) };
    }
  }
  return null;
}

/** The helpers scripts get; `labels` and `colours` are the host's for channels. */
export function makeHelpers(labels = {}, colours = {}) {
  const label = (key) => labels[key] ?? fieldLabel(key);
  const colour = (key) => colours[key] ?? fieldColour(key);
  const series = (result, key) => (result && result.kind === "streams" ? result.series.find((s) => s.channel === key) : undefined);

  function pair(result, xKey, yKey) {
    const xs = series(result, xKey);
    const ys = series(result, yKey);
    if (!xs || !ys) return [];
    // Gaps shorten series differently, so match samples by x, not index.
    const byX = new Map();
    xs.x.forEach((x, i) => Number.isFinite(xs.y[i]) && byX.set(x, xs.y[i]));
    const out = [];
    ys.x.forEach((x, i) => {
      const v = byX.get(x);
      if (v !== undefined && Number.isFinite(ys.y[i])) out.push([v, ys.y[i]]);
    });
    return out;
  }

  function streams(ctx, keys, opts = {}) {
    if (!ctx.activity) throw new Error("h.streams needs an activity: use it on activity pages");
    return {
      kind: "streams",
      activity: ctx.activity.id,
      channels: keys,
      x_axis: ctx.xAxis,
      window: opts.window ?? null,
      max_points: opts.every ? 1_000_000 : 3000,
    };
  }

  const size = (el) => ({ width: el.clientWidth || 400, height: el.clientHeight || 300 });

  function frame(el, margin = {}) {
    const m = { top: 12, right: 12, bottom: 32, left: 48, ...margin };
    const { width, height } = size(el);
    const svg = d3.select(el).append("svg").attr("width", width).attr("height", height).style("display", "block");
    const g = svg.append("g").attr("transform", `translate(${m.left},${m.top})`);
    return { svg, g, width: Math.max(0, width - m.left - m.right), height: Math.max(0, height - m.top - m.bottom) };
  }

  function axes(f, x, y, labels = {}) {
    f.g.append("g").attr("transform", `translate(0,${f.height})`).call(d3.axisBottom(x).ticks(Math.max(2, Math.floor(f.width / 80))));
    f.g.append("g").call(d3.axisLeft(y).ticks(Math.max(2, Math.floor(f.height / 30))));
    const text = (x, y, anchor, t) => f.g.append("text").attr("x", x).attr("y", y).attr("text-anchor", anchor).style("fill", "var(--muted)").text(t);
    if (labels.x) text(f.width, f.height + 28, "end", labels.x);
    if (labels.y) text(4, 0, "start", labels.y).attr("dy", "0.7em");
  }

  function line(f, s, x, y, opts = {}) {
    const points = Array.from(s.x, (xv, i) => [xv, s.y[i]]);
    f.g.append("path")
      .datum(points)
      .attr("fill", "none")
      .style("stroke", opts.colour ?? colour(s.channel))
      .attr("stroke-width", opts.width ?? 1.5)
      .attr("d", d3.line().defined((p) => Number.isFinite(p[1])).x((p) => x(p[0])).y((p) => y(p[1])));
  }

  function message(el, text) {
    const p = document.createElement("p");
    p.textContent = text;
    p.style.cssText = "margin:8px;color:var(--muted)";
    el.appendChild(p);
  }

  function scatter(el, points, opts = {}) {
    if (points.length === 0) return message(el, "Nothing to plot: no samples have both values.");
    const f = frame(el);
    const x = d3.scaleLinear().domain(d3.extent(points, (p) => p[0])).nice().range([0, f.width]);
    const y = d3.scaleLinear().domain(d3.extent(points, (p) => p[1])).nice().range([f.height, 0]);
    axes(f, x, y, opts);
    f.g.append("g")
      .selectAll("circle")
      .data(points)
      .join("circle")
      .attr("cx", (p) => x(p[0]))
      .attr("cy", (p) => y(p[1]))
      .attr("r", opts.radius ?? 1.5)
      // Styles, not attributes: CSS variables are not resolved in SVG
      // attributes everywhere.
      .style("fill", opts.colour ?? "var(--accent)")
      .attr("fill-opacity", 0.35);
  }

  function theme() {
    const css = getComputedStyle(document.documentElement);
    const v = (name) => css.getPropertyValue(name).trim();
    return {
      bg: v("--bg"),
      panel: v("--panel"),
      fg: v("--fg"),
      muted: v("--muted"),
      border: v("--border"),
      grid: v("--grid"),
      accent: v("--accent"),
      hoverLine: v("--hover-line"),
      selection: v("--selection"),
      font: v("--font"),
    };
  }

  return { streams, series, pair, size, frame, axes, line, scatter, message, label, colour, theme };
}

/**
 * A chart type from a script's default export. Each draw goes into a fresh
 * element that replaces the shown one only if `draw` succeeds, so a script
 * with an error keeps its last good drawing on screen.
 */
export function fromScript(script, h) {
  if (!script || typeof script.draw !== "function") {
    throw new Error("a chart script's default export needs draw(el, data, ctx, settings, h)");
  }
  return {
    name: String(script.name ?? "Chart script"),
    scope: script.scope ?? "activity",
    configSchema: settingsSchema(script.settings, script.schema),
    defaultConfig: { ...(script.settings ?? {}) },
    requests: (config, ctx) => (typeof script.data === "function" ? script.data(ctx, config, h) : []),
    mount(root, data, config, ctx) {
      let current = { data, config };
      let shown = null;
      let size = { width: root.clientWidth, height: root.clientHeight };
      const drop = (s) => {
        try {
          if (typeof s.cleanup === "function") s.cleanup();
        } finally {
          s.el.remove();
        }
      };
      function draw() {
        const el = document.createElement("div");
        el.style.cssText = "position:absolute;inset:0;visibility:hidden";
        root.appendChild(el);
        let cleanup;
        try {
          cleanup = script.draw(el, current.data, ctx, current.config, h);
        } catch (err) {
          el.remove();
          throw err;
        }
        if (shown) drop(shown);
        el.style.visibility = "";
        shown = { el, cleanup };
      }
      draw();
      return {
        update(nextData, nextConfig) {
          current = { data: nextData, config: nextConfig };
          draw();
        },
        resize(width, height) {
          if (width === size.width && height === size.height) return;
          size = { width, height };
          draw();
        },
        destroy() {
          if (shown) drop(shown);
          shown = null;
        },
      };
    },
  };
}
