import { describe, expect, it } from "vitest";
import { parsePluginMessage } from "../src/plugins/bridge";
import {
  d3Module,
  errorLocation,
  fieldLabel,
  fromScript,
  groupKeys,
  linkModules,
  makeHelpers,
  paintValue,
  rebaseConfig,
  sameRequests,
  settingsSchema,
} from "../src/scripts/runtime.js";
import { scriptChartId, scriptName } from "../src/scripts/host";

const series = (channel: string, x: number[], y: number[]) => ({ channel, unit: null, x: Float32Array.from(x), y: Float32Array.from(y) });

describe("chart script runtime", () => {
  it("makes a settings form from defaults and hints", () => {
    expect(settingsSchema({ x: "power", window: 30, smooth: true, keys: ["a"] }, { x: { title: "Across", enum: ["power", "hr"] } })).toEqual({
      type: "object",
      properties: {
        x: { type: "string", title: "Across", enum: ["power", "hr"], enumTitles: undefined },
        window: { type: "number", title: "Window" },
        smooth: { type: "boolean", title: "Smooth" },
      },
    });
    expect(fieldLabel("vertical_ratio")).toBe("Vertical ratio");
  });

  it("keeps changed settings when the defaults change", () => {
    const old = { x: "power", y: "hr", n: 1 };
    const next = { x: "speed", y: "hr", z: true };
    expect(rebaseConfig({ x: "power", y: "cadence", n: 1 }, old, next)).toEqual({ x: "speed", y: "cadence", z: true });
    expect(sameRequests([{ kind: "laps", activity: 1 }], [{ kind: "laps", activity: 1 }])).toBe(true);
  });

  it("finds error locations in any module, from WebKit fields or stacks", () => {
    const files: [string, string][] = [
      ["blob:null/1", "lib/pace.js"],
      ["blob:null/2", "a.js"],
      ["lib/pace.js", "lib/pace.js"],
      ["a.js", "a.js"],
    ];
    expect(errorLocation({ sourceURL: "blob:null/2", line: 7, column: 3 }, files)).toEqual({ file: "a.js", line: 7, column: 3 });
    // The innermost frame in a known module wins: here the shared helper.
    expect(errorLocation({ stack: "toKmh@blob:null/1:12:5\ndraw@blob:null/2:30:1" }, files)).toEqual({ file: "lib/pace.js", line: 12, column: 5 });
    expect(errorLocation({ stack: "    at draw (a.js:4:9)" }, files)).toEqual({ file: "a.js", line: 4, column: 9 });
    expect(errorLocation({ stack: "elsewhere:1:1" }, files)).toBeNull();
    expect(errorLocation("boom", files)).toBeNull();
  });

  it("links modules dependencies first and offers d3 as a module", () => {
    let n = 0;
    const sources: string[] = [];
    const linked = linkModules(
      [
        { token: "__harrier_module_1__", path: "lib/pace.js", source: 'import * as d3 from "__harrier_module_d3__"; export const k = 3.6;' },
        { token: "__harrier_module_0__", path: "a.js", source: 'import { k } from "__harrier_module_1__"; export default { k };' },
      ],
      (src) => {
        sources.push(src);
        return `blob:${++n}`;
      },
      { __harrier_module_d3__: "blob:d3" },
    );
    expect(linked).toEqual([
      ["blob:1", "lib/pace.js"],
      ["blob:2", "a.js"],
    ]);
    expect(sources[0]).toContain('from "blob:d3"');
    expect(sources[1]).toContain('from "blob:1"');
    expect(sources[1]).toContain("//# sourceURL=a.js");
    expect(d3Module({ scaleLinear: 1, extent: 2, "not-a-name": 3 })).toContain("export const { scaleLinear, extent } = d3;");
  });

  it("makes aligned columns from a streams result", () => {
    const h = makeHelpers();
    const result = {
      kind: "streams",
      x_axis: "time",
      length: 5,
      series: [series("speed", [0, 1, 1.5, 3, 4], [3, 3.1, NaN, 3.3, 3.4]), series("hr", [0, 1, 2, 3, 4], [130, 131, 132, NaN, 134])],
    };
    const cols = h.columns(result) as Record<string, Float32Array>;
    expect(Array.from(cols.time)).toEqual([0, 1, 1.5, 2, 3, 4]);
    expect(cols.x).toBe(cols.time);
    expect(Array.from(cols.speed).map((v) => (Number.isNaN(v) ? null : Math.round(v * 10) / 10))).toEqual([3, 3.1, null, null, 3.3, 3.4]);
    expect(Array.from(cols.hr).map((v) => (Number.isNaN(v) ? null : v))).toEqual([130, 131, null, 132, null, 134]);
    expect(h.columns(undefined)).toEqual({});
    expect(Object.keys(h.columns({ ...result, x_axis: "distance" }))).toEqual(["speed", "hr", "distance", "x"]);
  });

  it("says what is wrong when a helper gets something that is not a stream name", () => {
    const h = makeHelpers();
    const result = { kind: "streams", x_axis: "time", length: 1, series: [series("speed", [0], [3])] };
    expect(() => h.pair(result, NaN, "hr")).toThrow('h.pair: x should be a stream name such as "speed", got NaN');
    expect(() => h.label(["speed"])).toThrow(/got a list .*pick one, such as s\.x\[0\]/);
    expect(() => h.series({ kind: "laps", laps: [] }, "hr")).toThrow('h.series: expected a streams result, got a "laps" result');
    expect(() => h.streams({ activity: { id: 1 }, xAxis: "time" }, "speed")).toThrow(/keys should be a list/);
    expect(() => h.columns({ kind: "pmc" })).toThrow(/columns: expected a streams result/);
  });

  it("gives scripts groups of streams, read every second unless they ask otherwise", () => {
    const chart = fromScript(
      { name: "Heat", streams: { x: ["speed"], y: ["hr", "power"], z: [] }, settings: { bins: 20 }, draw() {} },
      makeHelpers(),
    );
    expect(chart.configSchema.properties).toMatchObject({
      x: { type: "array", format: "streams", title: "X" },
      z: { type: "array", format: "streams" },
      bins: { type: "number" },
    });
    expect(chart.defaultConfig).toEqual({ bins: 20, x: ["speed"], y: ["hr", "power"], z: [] });
    const ctx = { activity: { id: 4 }, xAxis: "time" } as never;
    // A saved single name still counts as a group of one.
    expect(chart.requests({ x: "cadence", y: ["hr", "speed"], z: [] }, ctx)).toEqual([
      { kind: "streams", activity: 4, channels: ["cadence", "hr", "speed"], x_axis: "time", window: null, max_points: 1_000_000 },
    ]);
    expect(chart.requests({ x: [], y: [], z: [] }, ctx)).toEqual([]);
    expect(chart.requests(chart.defaultConfig as Record<string, unknown>, { activity: null } as never)).toEqual([]);
    expect(groupKeys(["a", 3, ""])).toEqual(["a"]);
  });

  it("has colour settings: automatic, one colour, or by a stream it reads", () => {
    expect(paintValue(undefined)).toEqual({});
    expect(paintValue("auto")).toEqual({});
    expect(paintValue("purple")).toEqual({ colour: "purple" });
    expect(paintValue({ colour: "#ff0000", stream: "hr" })).toEqual({ colour: "#ff0000" });
    expect(paintValue({ stream: "grade", low: "#000" })).toEqual({ stream: "grade" });
    expect(paintValue({ stream: "grade", low: "#000", high: "#fff" })).toEqual({ stream: "grade", low: "#000", high: "#fff" });

    const chart = fromScript(
      { name: "C", streams: { x: ["speed"] }, settings: { fill: "teal" }, schema: { fill: { format: "colour", title: "Dots" } }, draw() {} },
      makeHelpers(),
    );
    expect(chart.configSchema.properties?.fill).toEqual({ format: "colour", title: "Dots" });
    const ctx = { activity: { id: 2 }, xAxis: "time" } as never;
    // The stream colouring the dots is read with the groups.
    expect(chart.requests({ x: ["speed"], fill: { stream: "Form Power" } }, ctx)).toMatchObject([{ channels: ["speed", "Form Power"] }]);
    expect(chart.requests({ x: ["speed"], fill: "teal" }, ctx)).toMatchObject([{ channels: ["speed"] }]);
  });

  it("pairs streams by x, so gaps of different lengths do not shift them", () => {
    const h = makeHelpers({ hr: "Heart rate" });
    const result = {
      kind: "streams",
      x_axis: "time",
      length: 5,
      // Downsampling left a gap marker at 1.5 in power only.
      series: [series("power", [0, 1, 1.5, 3, 4], [200, 210, NaN, 230, 240]), series("stance_time", [0, 1, 2, 3, 4], [250, 249, 248, NaN, 246])],
    };
    expect(h.pair(result, "power", "stance_time")).toEqual([
      [200, 250],
      [210, 249],
      [240, 246],
    ]);
    expect(h.pair(undefined, "power", "hr")).toEqual([]);
    expect(h.label("hr")).toBe("Heart rate");
    expect(h.label("Form Power")).toBe("Form Power");
    expect(h.streams({ activity: { id: 3 }, xAxis: "time" }, ["power"], { every: true })).toMatchObject({ kind: "streams", activity: 3, max_points: 1_000_000 });
    expect(() => h.streams({ activity: null, xAxis: "time" }, ["power"])).toThrow(/activity/);
    document.documentElement.style.setProperty("--accent", "#5aa0e6");
    expect(h.theme().accent).toBe("#5aa0e6");
  });

  it("adapts a script and keeps the last good drawing when draw fails", () => {
    let fail = false;
    const chart = fromScript(
      {
        name: "Test",
        settings: { label: "a" },
        data: (ctx: { activity: { id: number } }) => [{ kind: "laps", activity: ctx.activity.id }],
        draw(el: HTMLElement, _data: unknown, _ctx: unknown, s: { label: string }) {
          el.textContent = s.label;
          if (fail) throw new Error("y is undefined");
        },
      },
      makeHelpers(),
    );
    expect(chart).toMatchObject({ name: "Test", scope: "activity", defaultConfig: { label: "a" } });
    expect(chart.requests({}, { activity: { id: 9 } } as never)).toEqual([{ kind: "laps", activity: 9 }]);
    const root = document.createElement("div");
    const instance = chart.mount(root, [], { label: "first" }, {} as never);
    expect(root.textContent).toBe("first");
    fail = true;
    expect(() => instance.update([], { label: "broken" })).toThrow("y is undefined");
    expect(root.textContent).toBe("first");
    fail = false;
    instance.update([], { label: "fixed" });
    expect(root.textContent).toBe("fixed");
    expect(root.children).toHaveLength(1);
    instance.destroy();
    expect(root.children).toHaveLength(0);
    expect(() => fromScript({ name: "No draw" }, makeHelpers())).toThrow(/draw/);
  });

  it("names script charts and accepts their messages", () => {
    expect(scriptChartId("gct")).toBe("script:gct");
    expect(scriptName("script:gct")).toBe("gct");
    expect(scriptName("plugin:gct")).toBeNull();
    expect(parsePluginMessage({ type: "drawn" })).toEqual({ type: "drawn" });
    expect(parsePluginMessage({ type: "error", message: "x", line: 3, column: 1 })).toMatchObject({ line: 3 });
  });
});
