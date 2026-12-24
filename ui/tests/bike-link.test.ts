import { describe, expect, it } from "vitest";
import type { Direction } from "../src/api/bindings";
import { batchLabel, directionLabel, directionStatus, onOff, takeMode, takesLabel, withTakeMode } from "../src/lib/bike-link";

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
