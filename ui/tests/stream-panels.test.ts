import { describe, expect, it } from "vitest";
import { esc, isChannel, streamColour, streamDisplay, streamLabel } from "../src/charts/util";
import { addToPanel, movePanel, removeFromPanel, removePanel, showAll, streamOptions, unshown } from "../src/layout/stream-panels";

describe("stream keys", () => {
  it("label, colour and unit channels and fields", () => {
    expect(isChannel("power")).toBe(true);
    expect(isChannel("Power")).toBe(false);
    expect(streamLabel("hr")).toBe("Heart rate");
    expect(streamLabel("stance_time")).toBe("Stance time");
    expect(streamLabel("Form Power")).toBe("Form Power");
    expect(streamColour("vertical_oscillation")).toBe(streamColour("vertical_oscillation"));
    expect(streamDisplay("speed", "metric").unit).toBe("km/h");
    expect(streamDisplay("vertical_ratio", "metric", false, "percent").unit).toBe("%");
    expect(streamDisplay("Leg Spring Stiffness", "metric", false, "KN/m").unit).toBe("KN/m");
    expect(streamDisplay("stance_time", "imperial", false, "ms").scale(250)).toBe(250);
    expect(esc('<b title="x">')).toBe("&lt;b title=&quot;x&quot;&gt;");
  });
});

describe("plot panels", () => {
  const options = streamOptions(
    ["moving", "power", "hr", "lat"],
    [
      { key: "stance_time", unit: "ms" },
      { key: "Form Power", unit: "Watts" },
    ],
  );

  it("offer plottable channels in order, then fields", () => {
    expect(options.map((o) => o.key)).toEqual(["hr", "power", "stance_time", "Form Power"]);
    expect(options.filter((o) => o.field).map((o) => o.unit)).toEqual(["ms", "Watts"]);
  });

  it("edit without touching the input", () => {
    const panels = [["hr"], ["power"]];
    expect(addToPanel(panels, 1, "Form Power")).toEqual([["hr"], ["power", "Form Power"]]);
    expect(addToPanel(panels, 1, "power")).toEqual(panels);
    expect(removeFromPanel(panels, 0, "hr")).toEqual([["power"]]);
    expect(removePanel(panels, 1)).toEqual([["hr"]]);
    expect(movePanel(panels, 1, -1)).toEqual([["power"], ["hr"]]);
    expect(movePanel(panels, 1, 1)).toBe(panels);
    expect(panels).toEqual([["hr"], ["power"]]);
  });

  it("show every stream not shown yet in its own panel", () => {
    const panels = [["hr", "stance_time"]];
    expect(unshown(panels, options).map((o) => o.key)).toEqual(["power", "Form Power"]);
    expect(showAll(panels, options)).toEqual([["hr", "stance_time"], ["power"], ["Form Power"]]);
  });
});
