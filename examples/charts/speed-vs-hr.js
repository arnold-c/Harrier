// Speed against heart rate (or any streams), one dot per second. Shows the
// main pieces of a chart script: groups of streams chosen in the tile's
// settings, plain arrays from h.columns, maths on them (unit conversion
// and smoothing), d3 drawing, and hover shared with the other charts.

/** Trailing mean over `n` samples, skipping gaps; gaps stay gaps. */
function rolling(values, n) {
  if (!(n > 1)) return values;
  const out = new Float32Array(values.length);
  let sum = 0;
  let count = 0;
  for (let i = 0; i < values.length; i++) {
    if (Number.isFinite(values[i])) {
      sum += values[i];
      count++;
    }
    const leaving = i >= n ? values[i - n] : NaN;
    if (Number.isFinite(leaving)) {
      sum -= leaving;
      count--;
    }
    out[i] = Number.isFinite(values[i]) && count > 0 ? sum / count : NaN;
  }
  return out;
}

/** Values for display: speed in km/h or mph; other streams as stored. */
function display(key, values, imperial) {
  if (key !== "speed") return { values, unit: "" };
  const k = imperial ? 2.236936 : 3.6; // stored in m/s
  return { values: values.map((v) => v * k), unit: imperial ? "mph" : "km/h" };
}

/** @type {import("./harrier").Chart<{ x: string[], y: string[], colour: string[], dot: number, smooth: number }>} */
export default {
  name: "Speed vs heart rate",
  scope: "activity",
  // Groups of streams, picked in the tile's settings. y may hold several;
  // colour, if set, colours the dots by a third stream.
  streams: { x: ["speed"], y: ["hr"], colour: [] },
  settings: { dot: 1.5, smooth: 0 },
  schema: {
    colour: { title: "Colour by" },
    dot: { title: "Dot size" },
    smooth: { title: "Smoothing", enum: [0, 5, 15, 30, 60], enumTitles: ["None", "5 s", "15 s", "30 s", "60 s"] },
  },

  draw(el, [result], ctx, s, h) {
    const cols = h.columns(result);
    const [xKey] = s.x;
    const [cKey] = s.colour;
    if (!xKey || s.y.length === 0) return h.message(el, "Choose streams for x and y in the tile's settings.");
    const missing = [xKey, ...s.y, cKey].filter((key) => key && !cols[key]);
    if (missing.length) return h.message(el, `This activity has no ${missing.join(" or ")}.`);

    // Maths on plain arrays: smooth, then convert units.
    const imperial = ctx.units === "imperial";
    const xs = display(xKey, rolling(cols[xKey], s.smooth), imperial);
    const ys = s.y.map((key) => ({ key, ...display(key, rolling(cols[key], s.smooth), imperial) }));
    const shade = cKey ? cols[cKey] : null;

    // One point per second and y stream that has every value.
    const points = ys.flatMap(({ key, values }) =>
      d3
        .range(values.length)
        .filter((i) => Number.isFinite(xs.values[i] + values[i] + (shade ? shade[i] : 0)))
        .map((i) => ({ i, key, x: xs.values[i], y: values[i], c: shade ? shade[i] : null })),
    );
    if (points.length === 0) return h.message(el, "No seconds have all the values.");

    const f = h.frame(el, { right: 16 });
    const x = d3.scaleLinear().domain(d3.extent(points, (p) => p.x)).nice().range([0, f.width]);
    const y = d3.scaleLinear().domain(d3.extent(points, (p) => p.y)).nice().range([f.height, 0]);
    const withUnit = (key, unit) => (unit ? `${h.label(key)} (${unit})` : h.label(key));
    h.axes(f, x, y, { x: withUnit(xKey, xs.unit), y: ys.map((v) => withUnit(v.key, v.unit)).join(", ") });

    const colourBy = shade ? d3.scaleSequential(d3.interpolateViridis).domain(d3.extent(points, (p) => p.c)) : null;
    f.g.append("g")
      .selectAll("circle")
      .data(points)
      .join("circle")
      .attr("cx", (p) => x(p.x))
      .attr("cy", (p) => y(p.y))
      .attr("r", s.dot)
      .style("fill", (p) => (colourBy ? colourBy(p.c) : h.colour(p.key)))
      .attr("fill-opacity", 0.4);

    // Legend, top right: the y streams, or the colour scale's range.
    const legend = colourBy
      ? [[`${h.label(cKey)}: ${d3.format(".3~r")(colourBy.domain()[0])} → ${d3.format(".3~r")(colourBy.domain()[1])}`, "var(--muted)"]]
      : ys.length > 1
        ? ys.map((v) => [h.label(v.key), h.colour(v.key)])
        : [];
    legend.forEach(([text, colour], k) => {
      f.g.append("text").attr("x", f.width).attr("y", 12 + k * 14).attr("text-anchor", "end").style("fill", colour).text(text);
    });

    // Hover: ring the dots of the second hovered anywhere (plots, map),
    // and hovering here moves the hover everywhere else.
    const ring = f.g.append("g").style("pointer-events", "none");
    const unsubscribe = ctx.hover.subscribe((at) => {
      ring.selectAll("*").remove();
      if (at === null) return;
      const i = d3.bisectCenter(cols.x, at);
      for (const p of points.filter((p) => p.i === i)) {
        ring.append("circle")
          .attr("cx", x(p.x))
          .attr("cy", y(p.y))
          .attr("r", s.dot + 4)
          .attr("fill", "none")
          .style("stroke", "var(--fg)")
          .attr("stroke-width", 1.5);
      }
    });
    f.svg
      .on("pointermove", (event) => {
        const [mx, my] = d3.pointer(event, f.g.node());
        const nearest = d3.least(points, (p) => (x(p.x) - mx) ** 2 + (y(p.y) - my) ** 2);
        ctx.setHover(nearest ? cols.x[nearest.i] : null);
      })
      .on("pointerleave", () => ctx.setHover(null));

    // Runs before the next draw, so subscriptions do not pile up.
    return unsubscribe;
  },
};
