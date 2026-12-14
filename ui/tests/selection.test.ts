import { describe, expect, it } from "vitest";
import { clickSelect, modifiersOf, tickedRange } from "../src/lib/selection";
import type { Selection } from "../src/lib/selection";

const keys = ["a", "b", "c", "d", "e"];
const plain = { shift: false, additive: false };
const shift = { shift: true, additive: false };
const add = { shift: false, additive: true };
const shiftAdd = { shift: true, additive: true };
const none: Selection = { chosen: [], anchor: null };

describe("clickSelect", () => {
  it("selects only the clicked item on a plain click", () => {
    expect(clickSelect({ chosen: ["a", "c"], anchor: "c" }, keys, "d", plain)).toEqual({ chosen: ["d"], anchor: "d" });
  });

  it("keeps the item selected on a plain click of the only selection", () => {
    expect(clickSelect({ chosen: ["b"], anchor: "b" }, keys, "b", plain)).toEqual({ chosen: ["b"], anchor: "b" });
  });

  it("selects the inclusive range from the anchor on shift-click, either way", () => {
    const sel = clickSelect(none, keys, "b", plain);
    expect(clickSelect(sel, keys, "d", shift)).toEqual({ chosen: ["b", "c", "d"], anchor: "b" });
    expect(clickSelect(sel, keys, "a", shift)).toEqual({ chosen: ["a", "b"], anchor: "b" });
  });

  it("replaces the previous range on a second shift-click", () => {
    const sel = clickSelect({ chosen: ["b"], anchor: "b" }, keys, "e", shift);
    expect(clickSelect(sel, keys, "c", shift)).toEqual({ chosen: ["b", "c"], anchor: "b" });
  });

  it("acts as a plain click on shift-click without an anchor in the list", () => {
    expect(clickSelect(none, keys, "c", shift)).toEqual({ chosen: ["c"], anchor: "c" });
    expect(clickSelect({ chosen: ["x"], anchor: "x" }, keys, "c", shift)).toEqual({ chosen: ["c"], anchor: "c" });
  });

  it("adds and removes items on cmd/ctrl-click", () => {
    const one = clickSelect({ chosen: ["a"], anchor: "a" }, keys, "c", add);
    expect(one).toEqual({ chosen: ["a", "c"], anchor: "c" });
    expect(clickSelect(one, keys, "a", add)).toEqual({ chosen: ["c"], anchor: "a" });
  });

  it("adds the range to the selection on shift-cmd/ctrl-click", () => {
    expect(clickSelect({ chosen: ["a", "c"], anchor: "c" }, keys, "e", shiftAdd)).toEqual({ chosen: ["a", "c", "d", "e"], anchor: "c" });
  });
});

describe("tickedRange", () => {
  it("sets only the clicked box without shift", () => {
    expect(tickedRange(keys, "b", "d", false)).toEqual(["d"]);
  });

  it("sets the inclusive range from the anchor on shift-click, either way", () => {
    expect(tickedRange(keys, "b", "d", true)).toEqual(["b", "c", "d"]);
    expect(tickedRange(keys, "d", "a", true)).toEqual(["a", "b", "c", "d"]);
  });

  it("sets only the clicked box on shift-click without an anchor in the list", () => {
    expect(tickedRange(keys, null, "c", true)).toEqual(["c"]);
    expect(tickedRange(keys, "x", "c", true)).toEqual(["c"]);
  });

  it("works with numeric keys", () => {
    expect(tickedRange([10, 20, 30], 30, 20, true)).toEqual([20, 30]);
  });
});

describe("modifiersOf", () => {
  it("treats cmd and ctrl as additive", () => {
    expect(modifiersOf({ shiftKey: false, metaKey: true, ctrlKey: false })).toEqual(add);
    expect(modifiersOf({ shiftKey: false, metaKey: false, ctrlKey: true })).toEqual(add);
    expect(modifiersOf({ shiftKey: true, metaKey: false, ctrlKey: false })).toEqual(shift);
  });
});
