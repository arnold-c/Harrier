import { describe, expect, it } from "vitest";
import type { Season } from "../src/api/bindings";
import { canReparent, dateOverlap, flattenSeasonTree, reorderSibling, stepSeason } from "../src/lib/seasons";

const mk = (overrides: Partial<Season>): Season => ({
  id: 1,
  name: "Season",
  kind: "season",
  start_date: "2025-01-01",
  end_date: "2025-12-31",
  parent_id: null,
  colour: "#4e79a7",
  sort_order: 0,
  ...overrides,
});

describe("season hierarchy, reordering and overlap helpers", () => {
  it("flattens tree by sort_order and detects sibling overlaps", () => {
    const seasons: Season[] = [
      mk({ id: 1, name: "2025", kind: "season", start_date: "2025-01-01", end_date: "2025-12-31", sort_order: 10 }),
      mk({ id: 2, name: "Base", kind: "block", parent_id: 1, start_date: "2025-01-01", end_date: "2025-03-31", sort_order: 10 }),
      mk({ id: 3, name: "Build", kind: "block", parent_id: 1, start_date: "2025-03-15", end_date: "2025-05-31", sort_order: 20 }),
      mk({ id: 4, name: "Peak", kind: "phase", parent_id: 3, start_date: "2025-05-01", end_date: "2025-05-31", sort_order: 10 }),
    ];

    const rows = flattenSeasonTree(seasons);
    expect(rows.map((r) => [r.season.name, r.depth])).toEqual([
      ["2025", 0],
      ["Base", 1],
      ["Build", 1],
      ["Peak", 2],
    ]);
    // Base and Build overlap from 2025-03-15 to 2025-03-31 (17 days).
    expect(rows[1].overlaps).toHaveLength(1);
    expect(rows[1].overlaps[0]).toMatchObject({ withName: "Build", days: 17 });
    expect(rows[2].overlaps).toHaveLength(1);
    expect(rows[3].overlaps).toHaveLength(0);
  });

  it("prevents reparenting cycles and reorders siblings cleanly", () => {
    const seasons: Season[] = [
      mk({ id: 1, name: "2025", parent_id: null, sort_order: 10 }),
      mk({ id: 2, name: "Block A", kind: "block", parent_id: 1, sort_order: 10 }),
      mk({ id: 3, name: "Block B", kind: "block", parent_id: 1, sort_order: 20 }),
      mk({ id: 4, name: "Phase 1", kind: "phase", parent_id: 2, sort_order: 10 }),
    ];

    expect(canReparent(seasons, 1, 4)).toBe(false);
    expect(canReparent(seasons, 2, 2)).toBe(false);
    expect(canReparent(seasons, 3, 2)).toBe(true);
    expect(canReparent(seasons, 4, null)).toBe(true);

    const moved = reorderSibling(seasons, 3, -1);
    expect(moved.map((s) => [s.name, s.sort_order])).toEqual([
      ["Block B", 10],
      ["Block A", 20],
    ]);
    expect(dateOverlap("2025-01-01", "2025-01-10", "2025-01-11", "2025-01-20")).toBeNull();
  });

  it("steps forward and backward through seasons in display order", () => {
    const seasons: Season[] = [
      mk({ id: 1, name: "2025", kind: "season", sort_order: 10 }),
      mk({ id: 2, name: "Base", kind: "block", parent_id: 1, sort_order: 10 }),
      mk({ id: 3, name: "Build", kind: "block", parent_id: 1, sort_order: 20 }),
      mk({ id: 4, name: "2026", kind: "season", sort_order: 20 }),
    ];
    const rows = flattenSeasonTree(seasons);

    // Empty list returns null.
    expect(stepSeason([], null, 1)).toBeNull();
    expect(stepSeason([], null, -1)).toBeNull();

    // Unselected (e.g. rolling range active) enters at first or last season.
    expect(stepSeason(rows, null, 1)?.id).toBe(1);
    expect(stepSeason(rows, null, -1)?.id).toBe(4);
    expect(stepSeason(rows, 999, 1)?.id).toBe(1);
    expect(stepSeason(rows, 999, -1)?.id).toBe(4);

    // Steps through flattened hierarchy order and stops at either end.
    expect(stepSeason(rows, 1, 1)?.id).toBe(2);
    expect(stepSeason(rows, 2, 1)?.id).toBe(3);
    expect(stepSeason(rows, 3, 1)?.id).toBe(4);
    expect(stepSeason(rows, 4, 1)).toBeNull();

    expect(stepSeason(rows, 4, -1)?.id).toBe(3);
    expect(stepSeason(rows, 3, -1)?.id).toBe(2);
    expect(stepSeason(rows, 2, -1)?.id).toBe(1);
    expect(stepSeason(rows, 1, -1)).toBeNull();

    // Ignores unsaved rows without an id.
    const withUnsaved = flattenSeasonTree([mk({ id: null, name: "Draft", sort_order: 1 }), ...seasons]);
    expect(stepSeason(withUnsaved, null, 1)?.id).toBe(1);
    expect(stepSeason(withUnsaved, 1, -1)).toBeNull();
  });
});
