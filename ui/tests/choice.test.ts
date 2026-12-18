import { get } from "svelte/store";
import { afterEach, describe, expect, it } from "vitest";
import { chosenLabel, chosenSpan, clickChoice } from "../src/charts/choice";
import { chooseRanges, chosenRanges, clearSelection, selection, xAxis, zoomRange } from "../src/state/context";
import { makeContext } from "../src/layout/context";

const plain = { shiftKey: false, metaKey: false, ctrlKey: false };
const lap = (i: number) => ({ key: `lap:${i}`, label: `Lap ${i + 1}`, start_s: i * 100, end_s: (i + 1) * 100 });

describe("choosing laps", () => {
  afterEach(() => {
    clearSelection();
    xAxis.set("time");
  });

  it("toggles the only lap chosen with a plain click", () => {
    const keys = ["lap:0", "lap:1", "lap:2"];
    expect(clickChoice({ chosen: [], anchor: null }, keys, "lap:1", plain)).toEqual({ chosen: ["lap:1"], anchor: "lap:1" });
    expect(clickChoice({ chosen: ["lap:1"], anchor: "lap:1" }, keys, "lap:1", plain)).toEqual({ chosen: [], anchor: null });
    expect(clickChoice({ chosen: ["lap:0"], anchor: "lap:0" }, keys, "lap:2", { ...plain, shiftKey: true }).chosen).toEqual(keys);
  });

  it("names and spans the chosen laps", () => {
    expect(chosenLabel([lap(2), lap(0)])).toBe("Lap 1 – Lap 3");
    expect(chosenLabel([lap(1)])).toBe("Lap 2");
    expect(chosenLabel([])).toBeNull();
    expect(chosenSpan([lap(2), lap(0)])).toEqual({ start_s: 0, end_s: 300 });
  });

  it("selects and zooms to the chosen laps for every page; a range of one's own unchooses them", () => {
    chooseRanges([lap(1)], [100, 200]);
    expect(get(selection)).toEqual([100, 200]);
    expect(get(zoomRange)).toEqual([95, 205]);
    const ctx = makeContext({ activity: { id: 1, sport: "bike", date: "2026-01-01" }, range: null, season: null });
    ctx.setSelection([10, 20]);
    expect(get(chosenRanges)).toEqual([]);
    expect(get(selection)).toEqual([10, 20]);
    chooseRanges([lap(0)], [0, 100]);
    xAxis.set("distance");
    expect([get(chosenRanges), get(selection), get(zoomRange)]).toEqual([[], null, null]);
  });
});
