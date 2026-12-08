// A heatmap chart script: a third stream (z) as colour over two others.
// Copy it into your chart scripts folder. Each cell is a bin of x and y,
// coloured by the mean of z there, or by how many seconds fell in it when
// z is empty. With several x or y streams, the first of each is used.

/** @type {import("./harrier").Chart<{ x: string[], y: string[], z: string[], bins: number }>} */
export default {
  name: "Heatmap",
  scope: "activity",
  streams: { x: ["speed"], y: ["grade"], z: ["hr"] },
  settings: { bins: 24 },
  schema: { bins: { title: "Bins per axis" } },

  draw(el, [result], ctx, s, h) {
    const cols = h.columns(result);
    const [xKey] = s.x;
    const [yKey] = s.y;
    const [zKey] = s.z;
    if (!xKey || !yKey) return h.message(el, "Choose streams for x and y in the tile's settings.");
    const missing = [xKey, yKey, zKey].filter((key) => key && !cols[key]);
    if (missing.length) return h.message(el, `This activity has no ${missing.join(" or ")}.`);

    // Seconds with every value, as rows.
    const rows = d3
      .range(cols[xKey].length)
      .filter((i) => Number.isFinite(cols[xKey][i] + cols[yKey][i] + (zKey ? cols[zKey][i] : 0)))
      .map((i) => ({ x: cols[xKey][i], y: cols[yKey][i], z: zKey ? cols[zKey][i] : 1 }));
    if (rows.length === 0) return h.message(el, "No seconds have all the values.");

    const f = h.frame(el, { right: 56 });
    const x = d3.scaleLinear().domain(d3.extent(rows, (r) => r.x)).nice(s.bins).range([0, f.width]);
    const y = d3.scaleLinear().domain(d3.extent(rows, (r) => r.y)).nice(s.bins).range([f.height, 0]);
    const [x0, x1] = x.domain();
    const [y0, y1] = y.domain();
    const bx = (x1 - x0) / s.bins;
    const by = (y1 - y0) / s.bins;

    // Bin with d3.rollup: mean of z per cell, or the count of seconds.
    const cell = (v, lo, step) => Math.min(s.bins - 1, Math.floor((v - lo) / step));
    const cells = d3.rollups(
      rows,
      (rs) => (zKey ? d3.mean(rs, (r) => r.z) : rs.length),
      (r) => cell(r.x, x0, bx),
      (r) => cell(r.y, y0, by),
    );
    const values = cells.flatMap(([, ys]) => ys.map(([, v]) => v));
    const colour = d3.scaleSequential(d3.interpolateTurbo).domain(d3.extent(values));

    for (const [i, ys] of cells) {
      for (const [j, v] of ys) {
        f.g.append("rect")
          .attr("x", x(x0 + i * bx))
          .attr("y", y(y0 + (j + 1) * by))
          .attr("width", Math.max(0, x(x0 + bx) - x(x0)))
          .attr("height", Math.max(0, y(y0) - y(y0 + by)))
          .style("fill", colour(v))
          .append("title")
          .text(`${d3.format(".1f")(v)}`);
      }
    }
    h.axes(f, x, y, { x: h.label(xKey), y: h.label(yKey) });

    // A colour legend on the right.
    const legend = d3.scaleLinear().domain(colour.domain()).range([f.height, 0]);
    const lx = f.width + 16;
    f.g.append("g")
      .selectAll("rect")
      .data(d3.range(0, 1.0001, 0.02))
      .join("rect")
      .attr("x", lx)
      .attr("y", (t) => legend(colour.domain()[0] + t * (colour.domain()[1] - colour.domain()[0])) - f.height / 50)
      .attr("width", 8)
      .attr("height", f.height / 50 + 1)
      .style("fill", (t) => colour(colour.domain()[0] + t * (colour.domain()[1] - colour.domain()[0])));
    f.g.append("g").attr("transform", `translate(${lx + 8},0)`).call(d3.axisRight(legend).ticks(4));
    f.g.append("text")
      .attr("x", lx + 8)
      .attr("y", -2)
      .attr("text-anchor", "middle")
      .style("fill", "var(--muted)")
      .text(zKey ? h.label(zKey) : "Seconds");
  },
};
