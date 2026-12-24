import { describe, expect, it } from "vitest";
import type { Equipment, Sport } from "../src/api/bindings";
import { activeAt, bikeFirst, categoriesOf, categoryLabel, heldIn, heldNames, ruleCurrent, ruleLabel, slotsFor } from "../src/lib/equipment";

const item = (
  id: number,
  purchased_at: string | null,
  retired_at: string | null = null,
  sport: Sport = "bike",
  category = "bike",
): Equipment => ({
  id,
  athlete_id: 1,
  link_id: `l${id}`,
  name: `Item ${id}`,
  sport,
  category,
  equipment_type: "",
  purchased_at,
  retired_at,
  created_at: "2020-01-01T00:00:00Z",
  updated_at: "2020-01-01T00:00:00Z",
  review: false,
});

describe("equipment", () => {
  const old = item(1, "2020-01-01T00:00:00Z", "2025-01-01T00:00:00Z");
  const fresh = item(2, "2025-03-01T00:00:00Z");
  const skis = item(3, null, null, "ski", "skis");
  const boots = item(4, null, null, "ski", "boots");
  const shoes = item(5, null, null, "run", "shoes");
  const all = [old, fresh, skis, boots, shoes];

  it("knows when an item was in use", () => {
    expect(activeAt(old, "2024-06-01T10:00:00Z")).toBe(true);
    expect(activeAt(old, "2025-01-01T00:00:00Z")).toBe(false);
  });

  it("offers a slot per category of the activity's sport, with the items in use that day", () => {
    const ride = { sport: "bike" as Sport, start_utc: "2025-06-01T10:00:00Z", equipment_ids: [] };
    const slots = slotsFor(all, ride);
    expect(slots.map((s) => s.category)).toEqual(["bike"]);
    expect(slots[0].options.map((e) => e.id)).toEqual([2]);
    expect(slots[0].current).toBeNull();
    // Its current item whatever its dates.
    const held = slotsFor(all, { ...ride, equipment_ids: [1] });
    expect(held[0].options.map((e) => e.id)).toEqual([1, 2]);
    expect(held[0].current?.id).toBe(1);

    const ski = { sport: "ski" as Sport, start_utc: "2026-01-10T09:00:00Z", equipment_ids: [3] };
    expect(slotsFor(all, ski).map((s) => [s.category, s.current?.id ?? null])).toEqual([
      ["boots", null],
      ["skis", 3],
    ]);
    // An item of another sport still shows, so it can be taken off.
    const run = { sport: "run" as Sport, start_utc: "2026-01-10T09:00:00Z", equipment_ids: [2] };
    expect(slotsFor(all, run).map((s) => s.category)).toEqual(["bike", "shoes"]);
  });

  it("names and orders categories, bikes first", () => {
    expect(["skis", "bike", "boots"].sort(bikeFirst)).toEqual(["bike", "boots", "skis"]);
    expect(categoryLabel("ski boots")).toBe("Ski boots");
    expect(categoriesOf(all, "ski")).toEqual(["boots", "skis"]);
    expect(heldIn(all, [3, 4], "boots")?.id).toBe(4);
    expect(heldNames(all, [4, 2])).toEqual(["Item 2", "Item 4"]);
  });

  it("describes rules", () => {
    expect(ruleLabel({ kind: "device", value: "Edge 840" })).toBe("device Edge 840");
    expect(ruleLabel({ kind: "sub_sport", value: "road" })).toMatch(/^sub-sport /);
    const now = new Date("2026-02-01T00:00:00Z");
    expect(ruleCurrent({ valid_until: null }, now)).toBe(true);
    expect(ruleCurrent({ valid_until: "2026-01-01T00:00:00Z" }, now)).toBe(false);
  });
});
