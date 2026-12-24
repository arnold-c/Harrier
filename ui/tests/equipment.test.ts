import { describe, expect, it } from "vitest";
import type { Equipment } from "../src/api/bindings";
import { activeAt, equipmentFor, ruleCurrent, ruleLabel } from "../src/lib/equipment";

const item = (id: number, purchased_at: string | null, retired_at: string | null = null): Equipment => ({
  id,
  athlete_id: 1,
  link_id: `l${id}`,
  name: `Bike ${id}`,
  equipment_type: "",
  purchased_at,
  retired_at,
  created_at: "2020-01-01T00:00:00Z",
  updated_at: "2020-01-01T00:00:00Z",
  review: false,
});

describe("equipment", () => {
  it("offers the items in use on the day, and the current one", () => {
    const old = item(1, "2020-01-01T00:00:00Z", "2025-01-01T00:00:00Z");
    const fresh = item(2, "2025-03-01T00:00:00Z");
    expect(activeAt(old, "2024-06-01T10:00:00Z")).toBe(true);
    expect(activeAt(old, "2025-01-01T00:00:00Z")).toBe(false);
    expect(equipmentFor([old, fresh], "2025-06-01T10:00:00Z").map((e) => e.id)).toEqual([2]);
    expect(equipmentFor([old, fresh], "2025-06-01T10:00:00Z", 1).map((e) => e.id)).toEqual([1, 2]);
  });

  it("describes rules", () => {
    expect(ruleLabel({ kind: "device", value: "Edge 840" })).toBe("device Edge 840");
    expect(ruleLabel({ kind: "sub_sport", value: "road" })).toMatch(/^sub-sport /);
    const now = new Date("2026-02-01T00:00:00Z");
    expect(ruleCurrent({ valid_until: null }, now)).toBe(true);
    expect(ruleCurrent({ valid_until: "2026-01-01T00:00:00Z" }, now)).toBe(false);
  });
});
