// The chart-script runtime. Its source is loaded into every sandboxed chart
// frame (see plugins/bridge.ts), and the host imports the parts both sides
// share. So it is plain JavaScript with no imports; inside the frame, d3 is
// a global. Types: runtime.d.ts. What scripts see: the Chart and Helpers
// types in crates/harrier-service/src/chart_scripts/harrier.d.ts.

/** Colours for fields, picked by key so a field keeps its colour (d3's Tableau10). */
export const FIELD_COLOURS = ["#4e79a7", "#f28e2c", "#e15759", "#76b7b2", "#59a14f", "#edc949", "#af7aa1", "#ff9da7", "#9c755f", "#bab0ab"];

/** The token scripts' `import ... from "d3"` becomes; the frame links it to d3. */
export const D3_TOKEN = "__harrier_module_d3__";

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

/**
 * A colour setting's value: `{}` for each stream's own colour, `{ colour }`
 * for one colour (any CSS colour), or `{ stream, low?, high? }` to colour by
 * a stream, from `low` to `high` (viridis without them). A string is
 * taken as a colour, and "" or "auto" as automatic.
 */
export function paintValue(v) {
  if (typeof v === "string") return v === "" || v === "auto" ? {} : { colour: v };
  if (!v || typeof v !== "object") return {};
  if (typeof v.colour === "string" && v.colour) return { colour: v.colour };
  if (typeof v.stream === "string" && v.stream) {
    const out = { stream: v.stream };
    if (typeof v.low === "string" && typeof v.high === "string") Object.assign(out, { low: v.low, high: v.high });
    return out;
  }
  return {};
}

/** The settings a script's schema marks as colours. */
function colourKeys(hints) {
  return Object.entries(hints ?? {})
    .filter(([, hint]) => hint?.format === "colour")
    .map(([key]) => key);
}

/**
 * The settings form for a script: a stream picker per group of streams, a
 * colour setting per setting marked `format: "colour"`, and a field per
 * other string, number or boolean setting.
 */
export function settingsSchema(settings = {}, hints = {}, groups = {}) {
  const properties = {};
  const title = (key) => hints?.[key]?.title ?? fieldLabel(key);
  for (const key of Object.keys(groups ?? {})) {
    properties[key] = { type: "array", format: "streams", title: title(key), items: { type: "string" } };
  }
  for (const key of colourKeys(hints)) {
    if (!(key in properties)) properties[key] = { format: "colour", title: title(key) };
  }
  for (const [key, value] of Object.entries(settings ?? {})) {
    const type = { boolean: "boolean", number: "number", string: "string" }[typeof value];
    if (!type || key in properties) continue;
    properties[key] = { type, title: title(key) };
    const hint = hints?.[key] ?? {};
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
 * Where an error happened, as `{ file, line, column }`: `files` pairs each
 * name a module may appear under in errors (its blob URL or its path) with
 * its path. WebKit gives `sourceURL`, `line` and `column`; otherwise the
 * first stack frame in one of the files.
 */
export function errorLocation(err, files) {
  if (!err || typeof err !== "object") return null;
  const known = files.find(([name]) => name === err.sourceURL);
  if (known && Number.isFinite(err.line)) {
    return { file: known[1], line: err.line, column: Number.isFinite(err.column) ? err.column : 1 };
  }
  for (const frame of String(err.stack ?? "").split("\n")) {
    for (const [name, file] of files) {
      const at = frame.indexOf(name);
      if (at < 0) continue;
      const m = /^:(\d+):(\d+)/.exec(frame.slice(at + name.length));
      if (m) return { file, line: Number(m[1]), column: Number(m[2]) };
    }
  }
  return null;
}

/** An ES module exporting d3 (a global in frames), so scripts may `import * as d3 from "d3"`. */
export function d3Module(d3) {
  const names = Object.keys(d3).filter((k) => /^[A-Za-z_$][\w$]*$/.test(k) && k !== "default");
  return `const d3 = globalThis.d3;\nexport default d3;\nexport const { ${names.join(", ")} } = d3;\n`;
}

/**
 * Loads modules from the host (see scripts/modules.ts), dependencies
 * first: each gets a URL from `makeUrl` once the tokens of the modules it
 * imports are swapped for their URLs. `linked` gives URLs for tokens
 * already loaded, such as d3's. Returns each module's URL and path, in
 * order, so the last is the chart's.
 */
export function linkModules(modules, makeUrl, linked = {}) {
  const urls = new Map(Object.entries(linked));
  return modules.map((m) => {
    let source = m.source;
    for (const [token, url] of urls) source = source.split(token).join(url);
    const url = makeUrl(`${source}\n//# sourceURL=${m.path}`);
    urls.set(m.token, url);
    return [url, m.path];
  });
}

function describe(v) {
  if (Array.isArray(v)) return `a list (${JSON.stringify(v).slice(0, 40)}); a group holds several names, so pick one, such as s.x[0]`;
  if (typeof v === "string") return JSON.stringify(v);
  return String(v);
}

/** `v` if it is a stream name, else an error saying what `h.<fn>` got. */
function streamName(fn, what, v) {
  if (typeof v === "string" && v.length > 0) return v;
  throw new TypeError(`h.${fn}: ${what} should be a stream name such as "speed", got ${describe(v)}`);
}

/** A streams result, nothing, or an error saying what `h.<fn>` got. */
function streamsResult(fn, result) {
  if (result === undefined || result === null) return null;
  if (result.kind === "streams") return result;
  throw new TypeError(`h.${fn}: expected a streams result, got ${result.kind ? `a "${result.kind}" result` : String(result)}`);
}

/** The streams named by a group setting: a list of names, or one name. */
export function groupKeys(value) {
  const list = Array.isArray(value) ? value : typeof value === "string" ? [value] : [];
  return list.filter((k) => typeof k === "string" && k.length > 0);
}

/** The helpers scripts get; `labels` and `colours` are the host's for channels. */
export function makeHelpers(labels = {}, colours = {}) {
  const label = (key) => labels[streamName("label", "the stream", key)] ?? fieldLabel(key);
  const colour = (key) => colours[streamName("colour", "the stream", key)] ?? fieldColour(key);

  function series(result, key) {
    streamName("series", "the stream", key);
    return streamsResult("series", result)?.series.find((s) => s.channel === key);
  }

  function columns(result) {
    const r = streamsResult("columns", result);
    if (!r) return {};
    // Gaps shorten series differently, so rows are the union of samples.
    const xs = new Set();
    for (const s of r.series) for (const x of s.x) xs.add(x);
    const x = Float32Array.from([...xs].sort((a, b) => a - b));
    const row = new Map();
    x.forEach((v, i) => row.set(v, i));
    const out = {};
    for (const s of r.series) {
      const column = new Float32Array(x.length).fill(NaN);
      s.x.forEach((v, i) => (column[row.get(v)] = s.y[i]));
      out[s.channel] = column;
    }
    const axis = r.x_axis === "distance" ? "distance" : "time";
    if (!(axis in out)) out[axis] = x;
    out.x = x;
    return out;
  }

  function pair(result, xKey, yKey) {
    streamName("pair", "x", xKey);
    streamName("pair", "y", yKey);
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
    if (!Array.isArray(keys)) throw new TypeError(`h.streams: keys should be a list of stream names, got ${describe(keys)}`);
    keys.forEach((k) => streamName("streams", "each key", k));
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

  /**
   * Colours from a colour setting: a function of a sample index and the
   * stream being drawn. It also says its `mode` ("auto", "colour" or
   * "stream"), and when colouring by a stream, the `stream` and its d3
   * `scale` (for a legend), or the `missing` stream if this activity
   * lacks it (then colours are automatic).
   */
  function paint(value, cols = {}) {
    const p = paintValue(value);
    const auto = (i, key) => (key === undefined ? "var(--accent)" : colour(key));
    let of = auto;
    let mode = "auto";
    let scale = null;
    let missing = null;
    if (p.colour) {
      mode = "colour";
      of = () => p.colour;
    } else if (p.stream && cols[p.stream]) {
      const values = cols[p.stream];
      mode = "stream";
      scale = d3.scaleSequential(p.low ? d3.interpolateRgb(p.low, p.high) : d3.interpolateViridis).domain(d3.extent(values));
      of = (i) => (Number.isFinite(values[i]) ? scale(values[i]) : "var(--muted)");
    } else if (p.stream) {
      missing = p.stream;
    }
    return Object.assign((i, key) => of(i, key), { mode, stream: scale ? p.stream : null, scale, missing });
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

  return { streams, series, columns, pair, size, frame, axes, line, scatter, message, label, colour, paint, theme };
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
  const groups = script.streams ?? {};
  // Group settings are lists of names, whatever a saved setting holds.
  const withGroups = (config) => {
    const out = { ...config };
    for (const g of Object.keys(groups)) out[g] = groupKeys(config?.[g]);
    return out;
  };
  return {
    name: String(script.name ?? "Chart script"),
    scope: script.scope ?? "activity",
    configSchema: settingsSchema(script.settings, script.schema, groups),
    defaultConfig: { ...(script.settings ?? {}), ...groups },
    requests(config, ctx) {
      const s = withGroups(config);
      if (typeof script.data === "function") return script.data(ctx, s, h);
      // Every stream of every group, and any stream a colour setting
      // colours by, every second.
      const painted = colourKeys(script.schema).flatMap((k) => paintValue(s[k]).stream ?? []);
      const keys = [...new Set([...Object.keys(groups).flatMap((g) => s[g]), ...painted])];
      return ctx.activity && keys.length ? [h.streams(ctx, keys, { every: true })] : [];
    },
    mount(root, data, config, ctx) {
      let current = { data, config: withGroups(config) };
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
          current = { data: nextData, config: withGroups(nextConfig) };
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
