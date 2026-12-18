import { afterEach, describe, expect, it } from "vitest";
import { CHANNEL_COLOURS, DEFAULT_CHANNEL_COLOURS, defaultStreamColour, setStreamColours, streamColour } from "../src/charts/util";
import { parseStreamColours, withStreamColour } from "../src/lib/stream-colours";

describe("stream colours", () => {
  afterEach(() => setStreamColours({}));

  it("colours channels and fields as the user chose, else as before", () => {
    const field = defaultStreamColour("stance_time");
    setStreamColours({ hr: "#000000", stance_time: "#ffffff" });
    expect(streamColour("hr")).toBe("#000000");
    expect(CHANNEL_COLOURS.hr).toBe("#000000");
    expect(streamColour("stance_time")).toBe("#ffffff");
    setStreamColours({});
    expect(streamColour("hr")).toBe(DEFAULT_CHANNEL_COLOURS.hr);
    expect(streamColour("stance_time")).toBe(field);
  });

  it("keeps only colours from the setting and drops reset ones", () => {
    expect(parseStreamColours({ hr: "#AABBCC", power: "red", "": "#000000" })).toEqual({ hr: "#AABBCC" });
    expect(parseStreamColours([1])).toEqual({});
    expect(withStreamColour({ hr: "#000000" }, "hr", null)).toEqual({});
    expect(withStreamColour({}, "power", "#123456")).toEqual({ power: "#123456" });
  });
});
