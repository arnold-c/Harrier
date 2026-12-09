import { describe, expect, it } from "vitest";
import { DEFAULT_ZONE_ORDER, fromRows, newRow, priorityRows } from "../src/lib/zone-priority";
import type { PriorityRow } from "../src/lib/zone-priority";

describe("zone priority rows", () => {
  it("always starts with the all-sports row, in the default order when unset", () => {
    expect(priorityRows([])).toEqual([{ sport: null, sub_sport: null, kinds: DEFAULT_ZONE_ORDER }]);
    const rows = priorityRows([
      { sport: "run", sub_sport: null, kinds: ["pace", "hr"] },
      { sport: null, sub_sport: null, kinds: ["hr"] },
    ]);
    expect(rows.map((r) => r.sport)).toEqual([null, "run"]);
    expect(rows[0].kinds).toEqual(["hr", "", ""]);
    expect(rows[1].kinds).toEqual(["pace", "hr", ""]);
  });

  it("saves each kind once, dropping blanks and stray sub-sports", () => {
    const rows: PriorityRow[] = [
      { sport: null, sub_sport: "road", kinds: ["hr", "", "hr"] },
      { ...newRow("run"), sub_sport: " trail " },
    ];
    expect(fromRows(rows)).toEqual([
      { sport: null, sub_sport: null, kinds: ["hr"] },
      { sport: "run", sub_sport: "trail", kinds: ["power", "pace", "hr"] },
    ]);
  });

  it("refuses two rows for one sport", () => {
    expect(fromRows([...priorityRows([]), newRow("run"), newRow("run")])).toBe("Run has more than one row.");
  });
});
