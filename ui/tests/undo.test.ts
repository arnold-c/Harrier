import { describe, expect, it } from "vitest";
import { canRedo, canUndo, record, redo, startHistory, undo } from "../src/lib/undo";

describe("undo history", () => {
  it("undoes and redoes recorded values in order", () => {
    let h = record(record(startHistory(1), 2), 3);
    h = undo(h);
    expect(h.present).toBe(2);
    h = undo(h);
    expect(h.present).toBe(1);
    expect(canUndo(h)).toBe(false);
    h = redo(h);
    expect(h.present).toBe(2);
    expect(canRedo(h)).toBe(true);
  });

  it("drops undone values when a new one is recorded", () => {
    const h = record(undo(record(startHistory("a"), "b")), "c");
    expect(h).toEqual({ past: ["a"], present: "c", future: [] });
  });

  it("ignores a value equal to the present and moves past the ends", () => {
    const h = startHistory({ x: 1 });
    expect(record(h, { x: 1 })).toBe(h);
    expect(undo(h)).toBe(h);
    expect(redo(h)).toBe(h);
  });

  it("keeps a bounded number of earlier values", () => {
    const h = Array.from({ length: 150 }, (_, i) => i + 1).reduce(record, startHistory(0));
    expect(h.past).toHaveLength(100);
    expect(h.past[0]).toBe(50);
  });
});
