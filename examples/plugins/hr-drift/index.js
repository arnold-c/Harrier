// An example Harrier chart plugin. It runs in a sandboxed iframe with the
// host's d3 as a global and the theme as CSS variables. It can only read
// data through the requests its manifest declares.

/* global d3 */

export default {
  id: "plugin:me.hrv-trend",
  name: "HR drift by week",
  scope: "overview",
  configSchema: {
    type: "object",
    properties: {
      sport: { type: "string", title: "Sport", enum: ["bike", "run"] },
    },
  },
  defaultConfig: { sport: "bike" },

  requests(config, ctx) {
    const range = { from: ctx.range?.from ?? null, to: ctx.range?.to ?? null };
    return [
      { kind: "metric-series", metric: "avg_hr", aggregation: "week", stat: "mean", sports: [config.sport], ...range },
      { kind: "metric-series", metric: "avg_power", aggregation: "week", stat: "mean", sports: [config.sport], ...range },
    ];
  },

  mount(el, data, config) {
    let current = data;
    let size = { width: el.clientWidth || 400, height: el.clientHeight || 200 };

    function render() {
      el.innerHTML = "";
      const [hr, power] = current;
      if (!hr || hr.kind !== "metric-series" || !power || power.kind !== "metric-series") {
        el.textContent = "No data.";
        return;
      }
      const byWeek = new Map(power.points.map((p) => [p.date, p.value]));
      const points = hr.points
        .filter((p) => byWeek.get(p.date) > 0)
        .map((p) => ({ date: new Date(p.date + "T12:00:00"), ratio: p.value / byWeek.get(p.date) }));
      if (points.length === 0) {
        el.textContent = "Needs weeks with both heart rate and power.";
        return;
      }
      const m = { top: 12, right: 12, bottom: 22, left: 44 };
      const w = size.width - m.left - m.right;
      const h = size.height - m.top - m.bottom;
      const svg = d3.select(el).append("svg").attr("width", size.width).attr("height", size.height);
      const g = svg.append("g").attr("transform", `translate(${m.left},${m.top})`);
      const x = d3.scaleTime().domain(d3.extent(points, (p) => p.date)).range([0, w]);
      const y = d3.scaleLinear().domain(d3.extent(points, (p) => p.ratio)).nice().range([h, 0]);
      g.append("g").attr("transform", `translate(0,${h})`).call(d3.axisBottom(x).ticks(5));
      g.append("g").call(d3.axisLeft(y).ticks(5));
      g.append("path")
        .datum(points)
        .attr("fill", "none")
        .attr("stroke", "var(--accent)")
        .attr("stroke-width", 2)
        .attr("d", d3.line().x((p) => x(p.date)).y((p) => y(p.ratio)));
      g.append("text").attr("x", 4).attr("y", 0).attr("fill", "var(--muted)").text(`bpm per watt, ${config.sport}`);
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
