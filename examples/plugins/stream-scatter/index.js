// An example activity plugin: one stream against another, a dot per second.
//
// Streams are channels ("hr", "power", "speed", "cadence", ...) or fields
// kept from the activity's file under the file's own names: running
// dynamics such as "stance_time" or "vertical_oscillation", and Connect IQ
// fields such as Stryd's "Form Power" or "Leg Spring Stiffness". A
// `stream-info` request lists what an activity has, with each field's unit;
// a `streams` request reads channels and fields alike.

/* global d3 */

export default {
  id: "plugin:me.stream-scatter",
  name: "Stream scatter",
  scope: "activity",
  configSchema: {
    type: "object",
    properties: {
      x: { type: "string", title: "Across (channel or field)" },
      y: { type: "string", title: "Up (channel or field)" },
    },
  },
  defaultConfig: { x: "power", y: "stance_time" },

  requests(config, ctx) {
    if (!ctx.activity) return [];
    return [
      { kind: "stream-info", activity: ctx.activity.id },
      // Enough points that nothing is downsampled, so both series keep
      // every second and pair up by index.
      { kind: "streams", activity: ctx.activity.id, channels: [config.x, config.y], max_points: 1000000 },
    ];
  },

  mount(el, data, config) {
    let current = data;
    let size = { width: el.clientWidth || 400, height: el.clientHeight || 300 };

    function render() {
      el.innerHTML = "";
      const [info, streams] = current;
      if (!info || info.kind !== "stream-info" || !streams || streams.kind !== "streams") {
        el.textContent = "No data.";
        return;
      }
      const byKey = new Map(streams.series.map((s) => [s.channel, s]));
      const xs = byKey.get(config.x);
      const ys = byKey.get(config.y);
      if (!xs || !ys) {
        const names = [...info.channels, ...info.fields.map((f) => f.key)];
        el.textContent = `This activity has no ${xs ? config.y : config.x}. It has: ${names.join(", ")}.`;
        return;
      }
      const points = [];
      for (let i = 0; i < Math.min(xs.y.length, ys.y.length); i++) {
        if (Number.isFinite(xs.y[i]) && Number.isFinite(ys.y[i])) points.push([xs.y[i], ys.y[i]]);
      }
      // Fields carry the file's unit; channels have documented units.
      const unit = (s) => (s.unit ? ` (${s.unit})` : "");

      const m = { top: 12, right: 12, bottom: 34, left: 50 };
      const w = size.width - m.left - m.right;
      const h = size.height - m.top - m.bottom;
      const svg = d3.select(el).append("svg").attr("width", size.width).attr("height", size.height);
      const g = svg.append("g").attr("transform", `translate(${m.left},${m.top})`);
      const x = d3.scaleLinear().domain(d3.extent(points, (p) => p[0])).nice().range([0, w]);
      const y = d3.scaleLinear().domain(d3.extent(points, (p) => p[1])).nice().range([h, 0]);
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(6));
      g.append("g").call(d3.axisLeft(y).ticks(5));
      g.append("g")
        .selectAll("circle")
        .data(points)
        .join("circle")
        .attr("cx", (p) => x(p[0]))
        .attr("cy", (p) => y(p[1]))
        .attr("r", 1.5)
        .style("fill", "var(--accent)")
        .attr("fill-opacity", 0.3);
      g.append("text").attr("x", w).attr("y", h + 30).attr("text-anchor", "end").attr("fill", "var(--muted)").text(config.x + unit(xs));
      g.append("text").attr("x", 4).attr("y", 0).attr("fill", "var(--muted)").text(config.y + unit(ys));
    }

    render();
    return {
      update(next, nextConfig) {
        current = next;
        config = nextConfig;
        render();
      },
      resize(width, height) {
        size = { width, height };
        render();
      },
      destroy() {
        el.innerHTML = "";
      },
    };
  },
};
