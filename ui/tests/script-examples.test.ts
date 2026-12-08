import * as d3 from "d3";
import { beforeAll, describe, expect, it } from "vitest";
import heatmapSource from "../../examples/charts/heatmap.js?raw";
import speedSource from "../../examples/charts/speed-vs-hr.js?raw";
import { writable } from "svelte/store";
import templateSource from "../../crates/harrier-service/src/chart_scripts/template.js?raw";
import { CHANNEL_COLOURS, CHANNEL_LABELS } from "../src/charts/util";
import { fromScript, makeHelpers } from "../src/scripts/runtime.js";

/** A script's default export, from source as the app would load it. */
function load(source: string) {
  return new Function(`${source.replace("export default", "return")}`)();
}

const seconds = d3.range(0, 600);
const series = (channel: string, f: (t: number) => number) => ({
  channel,
  unit: null,
  x: Float32Array.from(seconds),
  y: Float32Array.from(seconds, f),
});
const result = {
  kind: "streams",
  x_axis: "time",
  length: seconds.length,
  series: [series("speed", (t) => 3 + Math.sin(t / 50)), series("grade", (t) => 5 * Math.cos(t / 80)), series("hr", (t) => 130 + t / 20)],
};

const hover = writable<number | null>(null);
const ctx = { units: "metric", xAxis: "time", hover, setHover: (x: number | null) => hover.set(x) };

function draw(script: unknown, config: Record<string, unknown>): HTMLElement {
  // As the app does: its channel labels and colours.
  const chart = fromScript(script, makeHelpers({ ...CHANNEL_LABELS }, { ...CHANNEL_COLOURS }));
  const el = document.createElement("div");
  chart.mount(el, [result as never], { ...(chart.defaultConfig as Record<string, unknown>), ...config }, ctx as never);
  return el;
}

describe("chart script examples", () => {
  beforeAll(() => {
    (globalThis as unknown as { d3: unknown }).d3 = d3;
  });

  it("the new-chart template draws a dot per second per y stream", () => {
    const template = templateSource.replace("{{title}}", "Test").replace("{{name}}", '"Test"');
    const el = draw(load(template), { y: ["hr", "grade"] });
    expect(el.querySelectorAll("circle")).toHaveLength(2 * seconds.length);
    expect(draw(load(template), { x: [] }).textContent).toContain("Choose streams");
    expect(draw(load(template), { y: ["power"] }).textContent).toContain("has no power");
  });

  it("speed vs heart rate converts, smooths, colours and follows the hover", () => {
    const chart = load(speedSource);
    const el = draw(chart, { y: ["hr", "grade"], smooth: 30 });
    expect(el.querySelectorAll("circle").length).toBeGreaterThan(seconds.length);
    expect(el.textContent).toContain("Speed (km/h)");
    expect(el.textContent).toContain("Heart rate");
    hover.set(100);
    // Two rings: one per y stream at the hovered second.
    expect(el.querySelectorAll('circle[fill="none"]')).toHaveLength(2);
    hover.set(null);
    expect(el.querySelectorAll('circle[fill="none"]')).toHaveLength(0);
    const coloured = draw(chart, { fill: { stream: "grade", low: "#0000ff", high: "#ff0000" } });
    expect(coloured.textContent).toContain("Grade:");
    const fills = new Set([...coloured.querySelectorAll("circle")].map((c) => (c as SVGElement).style.fill));
    expect(fills.size).toBeGreaterThan(10);
    const purple = draw(chart, { fill: { colour: "purple" }, y: ["hr", "grade"] });
    expect(new Set([...purple.querySelectorAll("circle")].map((c) => (c as SVGElement).style.fill))).toEqual(new Set(["purple"]));
    expect(draw(chart, { fill: { stream: "Form Power" } }).textContent).toContain("has no Form Power");
  });

  it("the heatmap colours cells by z, or counts seconds without one", () => {
    const heatmap = load(heatmapSource);
    const cells = draw(heatmap, {}).querySelectorAll("g > rect");
    expect(cells.length).toBeGreaterThan(10);
    const counts = draw(heatmap, { z: [] });
    expect(counts.textContent).toContain("Seconds");
  });
});
