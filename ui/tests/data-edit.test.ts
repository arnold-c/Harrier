import { describe, expect, it } from "vitest";
import type { Anomaly } from "../src/api/client";
import {
  applyWrite,
  cellAfterKey,
  columnFor,
  dense,
  fillValues,
  flagsByCell,
  fromTsv,
  lengthFlagText,
  lengthPace,
  ordered,
  parseDuration,
  revertEdits,
  scaledToDistance,
  toTsv,
  withDraft,
  writeEdits,
} from "../src/lib/data-edit";
import type { GridStream } from "../src/lib/data-edit";

function grid(values: number[], read = values): GridStream {
  return { values: Float32Array.from(values), edited: new Uint8Array(values.length), read: Float32Array.from(read) };
}

describe("columns", () => {
  it("shows speed in the user's units and as pace when the sport reads so", () => {
    const kmh = columnFor("speed", "metric", "speed");
    expect(kmh.text(kmh.shown(10 / 3.6))).toBe("10.00");
    expect(kmh.stored(36)).toBeCloseTo(10);
    const pace = columnFor("speed", "metric", "km");
    expect(pace.label).toBe("Pace (/km)");
    expect(pace.text(pace.shown(1000 / 300))).toBe("5:00");
    expect(pace.stored(pace.parse("4:00") as number)).toBeCloseTo(1000 / 240);
    const mi = columnFor("distance", "imperial", "speed");
    expect(mi.shown(1609.344)).toBeCloseTo(1);
  });

  it("reads typed text: blank is a gap, nonsense is refused", () => {
    const hr = columnFor("hr", "metric", "speed");
    expect(hr.parse(" 150 ")).toBe(150);
    expect(hr.parse("")).toBeNull();
    expect(hr.parse("abc")).toBeUndefined();
    expect(parseDuration("1:02:03")).toBe(3723);
    expect(parseDuration("5:x")).toBeUndefined();
  });
});

describe("fill handle", () => {
  it("copies one value and continues a series of several", () => {
    expect(fillValues([5], 3)).toEqual([5, 5, 5]);
    expect(fillValues([1, 3], 3)).toEqual([5, 7, 9]);
    const trend = fillValues([1, 2, 4], 1);
    expect(trend[0]).toBeCloseTo(5.333, 2);
  });

  it("repeats the cells as they are when asked to copy", () => {
    expect(fillValues([1, 3], 3, true)).toEqual([1, 3, 1]);
  });

  it("orders a range dragged up and left", () => {
    expect(ordered({ r0: 5, c0: 2, r1: 1, c1: 0 })).toEqual({ r0: 1, c0: 0, r1: 5, c1: 2 });
  });
});

describe("moving through the grid", () => {
  const size = { rows: 100, cols: 4, page: 10 };
  const plain = { meta: false, shift: false };
  const at = { row: 5, col: 1 };

  it("steps with the arrows and stays within the grid", () => {
    expect(cellAfterKey("ArrowDown", at, size, plain)).toEqual({ row: 6, col: 1 });
    expect(cellAfterKey("ArrowLeft", at, size, plain)).toEqual({ row: 5, col: 0 });
    expect(cellAfterKey("ArrowLeft", { row: 5, col: 0 }, size, plain)).toEqual({ row: 5, col: 0 });
    expect(cellAfterKey("ArrowUp", { row: 0, col: 1 }, size, plain)).toEqual({ row: 0, col: 1 });
  });

  it("jumps to the edges, by pages, and along a row", () => {
    const meta = { meta: true, shift: false };
    expect(cellAfterKey("ArrowDown", at, size, meta)).toEqual({ row: 99, col: 1 });
    expect(cellAfterKey("ArrowRight", at, size, meta)).toEqual({ row: 5, col: 3 });
    expect(cellAfterKey("PageDown", at, size, plain)).toEqual({ row: 15, col: 1 });
    expect(cellAfterKey("End", at, size, plain)).toEqual({ row: 5, col: 3 });
    expect(cellAfterKey("Home", at, size, meta)).toEqual({ row: 0, col: 0 });
    expect(cellAfterKey("Tab", at, size, plain)).toEqual({ row: 5, col: 2 });
    expect(cellAfterKey("Tab", at, size, { meta: false, shift: true })).toEqual({ row: 5, col: 0 });
  });

  it("leaves other keys alone", () => {
    expect(cellAfterKey("a", at, size, plain)).toBeNull();
    expect(cellAfterKey("Enter", at, size, plain)).toBeNull();
  });
});

describe("copy and paste", () => {
  it("round-trips tab-separated rows and reads commas", () => {
    const rows = [
      ["1", "2"],
      ["3", ""],
    ];
    expect(fromTsv(toTsv(rows))).toEqual(rows);
    expect(fromTsv("4,5\r\n6,7\n")).toEqual([
      ["4", "5"],
      ["6", "7"],
    ]);
  });
});

describe("edits", () => {
  it("writes cells and undoes them to how they were", () => {
    const g = grid([1, 2, 3]);
    const { op, undo } = writeEdits("hr", g, 1, [9, NaN]);
    expect(op).toEqual({
      op: "write",
      stream: "hr",
      start: 1,
      cells: [
        { value: 9, edited: true },
        { value: null, edited: true },
      ],
    });
    if (op.op !== "write" || undo.op !== "write") throw new Error();
    applyWrite(g, op);
    expect(Array.from(g.values.slice(0, 2))).toEqual([1, 9]);
    expect(Number.isNaN(g.values[2])).toBe(true);
    applyWrite(g, undo);
    expect(Array.from(g.values)).toEqual([1, 2, 3]);
    expect(Array.from(g.edited)).toEqual([0, 0, 0]);
  });

  it("reverts cells to the file's values", () => {
    const g = grid([1, 9, 3], [1, 2, 3]);
    g.edited[1] = 1;
    const { op } = revertEdits("hr", g, 0, 3);
    if (op.op !== "write") throw new Error();
    applyWrite(g, op);
    expect(Array.from(g.values)).toEqual([1, 2, 3]);
  });

  it("scales a treadmill's speeds to the distance it showed", () => {
    expect(scaledToDistance([2, 2, NaN, 4], 16)).toEqual([4, 4, NaN, 8]);
  });
});

describe("pool lengths", () => {
  const length = (duration_s: number, active = true) => ({
    start_s: 0,
    duration_s,
    active,
    stroke: active ? "freestyle" : null,
    strokes: null,
    stroke_rate: null,
    speed: null,
  });

  it("gives a swum length's pace per 100", () => {
    expect(lengthPace(length(25), 25, "metric")).toBe(100);
    expect(lengthPace(length(25), 25, "imperial")).toBeCloseTo(91.44);
    expect(lengthPace(length(25, false), 25, "metric")).toBeNull();
    expect(lengthPace(length(25), null, "metric")).toBeNull();
  });

  it("says what a flag suggests", () => {
    expect(lengthFlagText({ index: 3, kind: "missed_turn", ratio: 2.04 })).toMatch(/two lengths \(2\.0×.*split/);
    expect(lengthFlagText({ index: 3, kind: "extra_turn", ratio: 0.5 })).toMatch(/merge/);
  });
});

describe("the page while editing", () => {
  it("loads the edited activity's streams with the draft", () => {
    const streams = (activity: number) => ({ kind: "streams" as const, activity, channels: ["hr" as const] });
    const [mine, other, laps] = withDraft([streams(1), streams(2), { kind: "laps", activity: 1 }], 1);
    expect(mine).toMatchObject({ edits: "draft" });
    expect(other).not.toHaveProperty("edits");
    expect(laps).not.toHaveProperty("edits");
    const asRead = { ...streams(1), edits: "none" as const };
    expect(withDraft([asRead], 1)[0]).toEqual(asRead);
    expect(withDraft([streams(1)], null)[0]).not.toHaveProperty("edits");
  });
});

describe("series and flags", () => {
  it("lays a series out one value a second", () => {
    const s = { channel: "hr" as const, unit: null, x: Float32Array.from([0, 1, 2.5, 3]), y: Float32Array.from([100, 101, NaN, 103]) };
    const d = dense(s, 5);
    expect(d[0]).toBe(100);
    expect(d[3]).toBe(103);
    expect(Number.isNaN(d[2]) && Number.isNaN(d[4])).toBe(true);
  });

  it("marks position flags on both coordinates", () => {
    const a: Anomaly[] = [
      { channel: "lat", start: 3, end: 4, kind: "jump" },
      { channel: "hr", start: 1, end: 3, kind: "spike" },
    ];
    const f = flagsByCell(a);
    expect(f.get("lon")?.get(3)).toBe("jump");
    expect([...(f.get("hr")?.keys() ?? [])]).toEqual([1, 2]);
  });
});
