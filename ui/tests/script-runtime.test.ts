import { describe, expect, it } from "vitest";
import { parsePluginMessage } from "../src/plugins/bridge";
import { errorLocation, fieldLabel, fromScript, makeHelpers, rebaseConfig, sameRequests, settingsSchema } from "../src/scripts/runtime.js";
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

  it("finds error locations from WebKit fields or stacks", () => {
    const url = "blob:null/1234";
    expect(errorLocation({ sourceURL: url, line: 7, column: 3 }, [url, "a.js"])).toEqual({ line: 7, column: 3 });
    expect(errorLocation({ stack: `draw@${url}:12:5\nrender@blob:null/9:1:1` }, [url, "a.js"])).toEqual({ line: 12, column: 5 });
    expect(errorLocation({ stack: "    at draw (a.js:4:9)" }, [url, "a.js"])).toEqual({ line: 4, column: 9 });
    expect(errorLocation({ stack: "elsewhere:1:1" }, [url, "a.js"])).toBeNull();
    expect(errorLocation("boom", [url])).toBeNull();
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
