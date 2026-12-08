// {{title}}: a Harrier chart script. Harrier redraws the chart every time
// this file is saved. harrier.d.ts, next to it, lists what a script can
// use, and harrier-streams.d.ts the streams in your library.

/** @type {import("./harrier").Chart<{ x: string[], y: string[], fill: import("./harrier").ColourSetting, dot: number }>} */
export default {
  name: {{name}},
  // "activity" pages, "overview" pages, or "both".
  scope: "activity",
  // Groups of streams, picked in the tile's settings from the streams the
  // activity has. Each holds any number: add z for a heatmap, say.
  streams: { x: ["speed"], y: ["hr"] },
  // Other settings and their defaults; each gets a field in the settings.
  // {} is automatic: each stream's own colour.
  settings: { fill: {}, dot: 1.5 },
  // fill is a colour setting: automatic, a colour picker, or a stream.
  schema: { fill: { title: "Dot colour", format: "colour" } },

  // Without a `data` function, the chart gets every stream of its groups
  // (and one a colour setting colours by), one value per second.
  // `h.columns` lines them up as plain arrays.
  draw(el, [result], ctx, s, h) {
    const cols = h.columns(result);
    const [xKey] = s.x;
    if (!xKey || s.y.length === 0) return h.message(el, "Choose streams for x and y in the tile's settings.");
    const paint = h.paint(s.fill, cols);
    const missing = [xKey, ...s.y, paint.missing].filter((key) => key && !cols[key]);
    if (missing.length) return h.message(el, `This activity has no ${missing.join(" or ")}.`);

    const f = h.frame(el);
    const x = d3.scaleLinear().domain(d3.extent(cols[xKey])).nice().range([0, f.width]);
    const y = d3
      .scaleLinear()
      .domain(d3.extent(s.y.flatMap((key) => d3.extent(cols[key]))))
      .nice()
      .range([f.height, 0]);
    h.axes(f, x, y, { x: h.label(xKey), y: s.y.map((key) => h.label(key)).join(", ") });

    // A dot per second per y stream.
    for (const key of s.y) {
      const seconds = d3.range(cols[xKey].length).filter((i) => Number.isFinite(cols[xKey][i] + cols[key][i]));
      f.g.append("g")
        .selectAll("circle")
        .data(seconds)
        .join("circle")
        .attr("cx", (i) => x(cols[xKey][i]))
        .attr("cy", (i) => y(cols[key][i]))
        .attr("r", s.dot)
        .style("fill", (i) => paint(i, key))
        .attr("fill-opacity", 0.35);
    }
  },
};
