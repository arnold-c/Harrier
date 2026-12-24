import { describe, expect, it } from "vitest";
import type { Bike, Direction } from "../src/api/bindings";
import {
  batchLabel,
  bikeActiveAt,
  bikesFor,
  directionLabel,
  directionStatus,
  onOff,
  ruleCurrent,
  ruleLabel,
  takeMode,
  takesLabel,
  withTakeMode,
} from "../src/lib/bikes";

const bike = (id: number, purchased_at: string | null, retired_at: string | null = null): Bike => ({
  id,
  athlete_id: 1,
  link_id: `l${id}`,
  name: `Bike ${id}`,
  bike_type: "",
  purchased_at,
  retired_at,
  created_at: "2020-01-01T00:00:00Z",
  updated_at: "2020-01-01T00:00:00Z",
  review: false,
});

const direction = (changes: Partial<Direction>): Direction => ({
  from: "harrier",
  to: "bikemaintenance",
  sends: true,
  receives: true,
  asks: false,
  batch_minutes: 0,
  flows: true,
  stopped_by: [],
  ...changes,
});

describe("bikes", () => {
  it("offers the bikes ridden on the day, and the current one", () => {
    const old = bike(1, "2020-01-01T00:00:00Z", "2025-01-01T00:00:00Z");
    const fresh = bike(2, "2025-03-01T00:00:00Z");
    expect(bikeActiveAt(old, "2024-06-01T10:00:00Z")).toBe(true);
    expect(bikeActiveAt(old, "2025-01-01T00:00:00Z")).toBe(false);
    expect(bikesFor([old, fresh], "2025-06-01T10:00:00Z").map((b) => b.id)).toEqual([2]);
    expect(bikesFor([old, fresh], "2025-06-01T10:00:00Z", 1).map((b) => b.id)).toEqual([1, 2]);
  });

  it("describes rules", () => {
    expect(ruleLabel({ kind: "device", value: "Edge 840" })).toBe("device Edge 840");
    expect(ruleLabel({ kind: "sub_sport", value: "road" })).toMatch(/^sub-sport /);
    const now = new Date("2026-02-01T00:00:00Z");
    expect(ruleCurrent({ valid_until: null }, now)).toBe(true);
    expect(ruleCurrent({ valid_until: "2026-01-01T00:00:00Z" }, now)).toBe(false);
  });
});

describe("the bike maintenance link", () => {
  it("says whether each direction flows and what stops it", () => {
    expect(batchLabel(0)).toBe("at once");
    expect(batchLabel(90)).toBe("every 1 h 30 min");
    expect(directionLabel(direction({}))).toBe("Harrier → Bike maintenance");
    expect(directionStatus(direction({ batch_minutes: 60 }))).toBe("Flowing, every 1 h");
    const stopped = direction({ flows: false, receives: false, stopped_by: ["bikemaintenance does not receive"] });
    expect(directionStatus(stopped)).toBe("Stopped: Bike maintenance does not receive");
    expect(onOff(null)).toBe("—");
    expect(directionStatus(direction({ asks: true }))).toBe("Flowing, at once; Bike maintenance asks first");
  });

  it("reads and sets how changes are taken", () => {
    expect(takesLabel({ receives: true, asks: true })).toBe("Asks first");
    expect(takesLabel({ receives: false, asks: false })).toBe("Off");
    const settings = { send: true, receive: true, batch_minutes: 0 };
    expect(takeMode(settings)).toBe("auto");
    expect(withTakeMode(settings, "ask")).toEqual({ ...settings, review: true });
    expect(takeMode(withTakeMode(settings, "off"))).toBe("off");
  });
});
