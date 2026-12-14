import { mount, tick, unmount } from "svelte";
import { get } from "svelte/store";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/api/client";
import type { Season } from "../src/api/bindings";
import { runAction } from "../src/app/actions";
import { canReparent, dateOverlap, flattenSeasonTree, reorderSibling, stepSeason } from "../src/lib/seasons";
import {
  FALLBACK_OVERVIEW_DEFAULT,
  customRanges,
  defaultOverviewRange,
  defaultOverviewRangeKey,
  parseDefaultOverviewRange,
  parseDefaultOverviewRangeKey,
  rangeChoice,
  resetUserPickedRange,
  resolveDefaultOverviewRange,
  rolling,
  seasonsReversed,
  selectRangeChoice,
} from "../src/state/context";
import SeasonPane from "../src/views/overview/SeasonPane.svelte";
import GeneralSettings from "../src/views/settings/GeneralSettings.svelte";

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

  it("reverses seasons and nested children at every level while keeping hierarchy valid", () => {
    const seasons: Season[] = [
      mk({ id: 1, name: "2024", kind: "season", start_date: "2024-01-01", end_date: "2024-12-31", sort_order: 10 }),
      mk({ id: 2, name: "2024 Base", kind: "block", parent_id: 1, start_date: "2024-01-01", end_date: "2024-04-30", sort_order: 10 }),
      mk({ id: 3, name: "2024 Build", kind: "block", parent_id: 1, start_date: "2024-04-15", end_date: "2024-08-31", sort_order: 20 }),
      mk({ id: 4, name: "2025", kind: "season", start_date: "2025-01-01", end_date: "2025-12-31", sort_order: 20 }),
      mk({ id: 5, name: "2025 Base", kind: "block", parent_id: 4, start_date: "2025-01-01", end_date: "2025-03-31", sort_order: 10 }),
      mk({ id: 6, name: "2025 Build", kind: "block", parent_id: 4, start_date: "2025-04-01", end_date: "2025-07-31", sort_order: 20 }),
      mk({ id: 7, name: "Phase 1", kind: "phase", parent_id: 6, start_date: "2025-04-01", end_date: "2025-05-15", sort_order: 10 }),
      mk({ id: 8, name: "Phase 2", kind: "phase", parent_id: 6, start_date: "2025-05-16", end_date: "2025-07-31", sort_order: 20 }),
      mk({ id: 9, name: "2026", kind: "season", start_date: "2026-01-01", end_date: "2026-12-31", sort_order: 30 }),
    ];

    const reversed = flattenSeasonTree(seasons, { reverse: true });
    expect(reversed.map((r) => [r.season.name, r.depth, r.siblingIndex, r.siblingCount])).toEqual([
      ["2026", 0, 0, 3],
      ["2025", 0, 1, 3],
      ["2025 Build", 1, 0, 2],
      ["Phase 2", 2, 0, 2],
      ["Phase 1", 2, 1, 2],
      ["2025 Base", 1, 1, 2],
      ["2024", 0, 2, 3],
      ["2024 Build", 1, 0, 2],
      ["2024 Base", 1, 1, 2],
    ]);
    // Overlap diagnostics remain intact in reversed order (2024 Base & 2024 Build).
    expect(reversed[7].overlaps).toHaveLength(1);
    expect(reversed[7].overlaps[0]).toMatchObject({ withName: "2024 Base", days: 16 });
    expect(reversed[8].overlaps).toHaveLength(1);

    // Stepping follows the reversed display order (most recent year first).
    expect(stepSeason(reversed, null, 1)?.name).toBe("2026");
    expect(stepSeason(reversed, null, -1)?.name).toBe("2024 Base");
    expect(stepSeason(reversed, 9, 1)?.name).toBe("2025");
    expect(stepSeason(reversed, 9, -1)).toBeNull();
  });

  it("reorders siblings in visual direction when reversed", () => {
    const seasons: Season[] = [
      mk({ id: 1, name: "2024", start_date: "2024-01-01", end_date: "2024-12-31", sort_order: 10 }),
      mk({ id: 2, name: "2025", start_date: "2025-01-01", end_date: "2025-12-31", sort_order: 20 }),
      mk({ id: 3, name: "2026", start_date: "2026-01-01", end_date: "2026-12-31", sort_order: 30 }),
    ];

    // Reversed display is [2026, 2025, 2024].
    // Moving 2026 up (-1) is already at top -> no-op.
    expect(reorderSibling(seasons, 3, -1, { reverse: true })).toEqual([]);
    // Moving 2024 down (+1) is already at bottom -> no-op.
    expect(reorderSibling(seasons, 1, 1, { reverse: true })).toEqual([]);

    // Moving 2026 down (+1) moves it below 2025 -> reversed display becomes [2025, 2026, 2024].
    const movedDown = reorderSibling(seasons, 3, 1, { reverse: true });
    expect(flattenSeasonTree(movedDown, { reverse: true }).map((r) => r.season.name)).toEqual(["2025", "2026", "2024"]);

    // Moving 2025 up (-1) from original list puts it above 2026 -> reversed display becomes [2025, 2026, 2024].
    const movedUp = reorderSibling(seasons, 2, -1, { reverse: true });
    expect(flattenSeasonTree(movedUp, { reverse: true }).map((r) => r.season.name)).toEqual(["2025", "2026", "2024"]);
  });
});

describe("SeasonPane season order toggle", () => {
  let host: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;
  let storedSeasons: Season[];

  beforeEach(() => {
    host = document.createElement("div");
    document.body.appendChild(host);
    seasonsReversed.set(false);
    defaultOverviewRange.set(FALLBACK_OVERVIEW_DEFAULT);
    customRanges.set([]);
    resetUserPickedRange();
    localStorage.clear();
    rangeChoice.set(rolling("6w"));
    storedSeasons = [
      mk({ id: 1, name: "2024", start_date: "2024-01-01", end_date: "2024-12-31", sort_order: 10 }),
      mk({ id: 2, name: "2025", start_date: "2025-01-01", end_date: "2025-12-31", sort_order: 20 }),
      mk({ id: 3, name: "2026", start_date: "2026-01-01", end_date: "2026-12-31", sort_order: 30 }),
    ];
    vi.spyOn(api, "seasonsList").mockImplementation(async () => storedSeasons.map((s) => ({ ...s })));
    vi.spyOn(api, "eventsList").mockResolvedValue([]);
    vi.spyOn(api, "seasonsUpsert").mockImplementation(async (s) => {
      const idx = storedSeasons.findIndex((x) => x.id === s.id);
      if (idx >= 0) storedSeasons[idx] = { ...s };
      return s;
    });
  });

  afterEach(() => {
    if (component) {
      void unmount(component);
      component = null;
    }
    host.remove();
    vi.restoreAllMocks();
    seasonsReversed.set(false);
    defaultOverviewRange.set(FALLBACK_OVERVIEW_DEFAULT);
    customRanges.set([]);
    resetUserPickedRange();
    localStorage.clear();
  });

  const displayedSeasonIds = () =>
    [...host.querySelectorAll<HTMLLIElement>("li[data-season-id]")].map((li) => Number(li.dataset.seasonId));

  it("reverses displayed seasons on button click and persists the preference", async () => {
    component = mount(SeasonPane, { target: host, props: { onfitcp: () => {} } });
    await vi.waitFor(() => expect(displayedSeasonIds()).toEqual([1, 2, 3]));

    const btn = host.querySelector<HTMLButtonElement>('button[aria-label="Reverse season order"]');
    expect(btn).not.toBeNull();
    expect(btn?.getAttribute("aria-pressed")).toBe("false");

    btn!.click();
    await tick();

    expect(displayedSeasonIds()).toEqual([3, 2, 1]);
    expect(btn?.getAttribute("aria-pressed")).toBe("true");
    expect(localStorage.getItem("harrier.seasonsReversed.v1")).toBe("true");

    // Clicking the ↓ button on the top reversed row (2026, id 3) moves it down below 2025 (id 2).
    const topRow = host.querySelector<HTMLLIElement>('li[data-season-id="3"]')!;
    const moveDownBtn = topRow.querySelector<HTMLButtonElement>('button[title="Move down"]');
    expect(topRow.querySelector('button[title="Move up"]')).toBeNull();
    expect(moveDownBtn).not.toBeNull();
    moveDownBtn!.click();
    await vi.waitFor(() => expect(displayedSeasonIds()).toEqual([2, 3, 1]));

    // Action toggles order back to normal.
    expect(runAction("season-reverse-order")).toBe(true);
    await tick();
    expect(displayedSeasonIds()).toEqual([1, 3, 2]);
    expect(localStorage.getItem("harrier.seasonsReversed.v1")).toBe("false");
  });

  it("applies a configured season/phase default on load unless user already picked a range", async () => {
    storedSeasons = [
      mk({ id: 1, name: "2026", kind: "season", start_date: "2026-01-01", end_date: "2026-12-31", sort_order: 10 }),
      mk({ id: 2, name: "Peak Phase", kind: "phase", parent_id: 1, start_date: "2026-05-01", end_date: "2026-06-15", sort_order: 10 }),
    ];
    defaultOverviewRange.set({ type: "season", id: 2 });
    rangeChoice.set(rolling("6w"));

    component = mount(SeasonPane, { target: host, props: { onfitcp: () => {} } });
    await vi.waitFor(() =>
      expect(get(rangeChoice)).toEqual({
        type: "season",
        id: 2,
        name: "Peak Phase",
        range: { from: "2026-05-01", to: "2026-06-15" },
      }),
    );

    // If user manually selects another range, remounting/reloading won't override it.
    selectRangeChoice(rolling("12m"));
    void unmount(component);
    component = mount(SeasonPane, { target: host, props: { onfitcp: () => {} } });
    await vi.waitFor(() => expect(displayedSeasonIds()).toEqual([1, 2]));
    expect(get(rangeChoice)).toMatchObject({ type: "rolling", key: "12m" });
  });
});

describe("default overview view setting", () => {
  let host: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    host = document.createElement("div");
    document.body.appendChild(host);
    seasonsReversed.set(false);
    defaultOverviewRange.set(FALLBACK_OVERVIEW_DEFAULT);
    customRanges.set([]);
    resetUserPickedRange();
    rangeChoice.set(rolling("6w"));
    localStorage.clear();
  });

  afterEach(() => {
    if (component) {
      void unmount(component);
      component = null;
    }
    host.remove();
    vi.restoreAllMocks();
    seasonsReversed.set(false);
    defaultOverviewRange.set(FALLBACK_OVERVIEW_DEFAULT);
    customRanges.set([]);
    resetUserPickedRange();
    rangeChoice.set(rolling("6w"));
    localStorage.clear();
  });

  it("parses, serializes and resolves rolling, custom, and season/phase defaults with safe fallback", () => {
    const seasons: Season[] = [
      mk({ id: 10, name: "2026", kind: "season", start_date: "2026-01-01", end_date: "2026-12-31", sort_order: 10 }),
      mk({ id: 11, name: "Taper", kind: "phase", parent_id: 10, start_date: "2026-09-01", end_date: "2026-09-20", sort_order: 10 }),
    ];
    const customs = [{ id: "cr-1", name: "Spring Block", kind: "fixed" as const, from: "2026-03-01", to: "2026-05-01" }];
    const today = new Date(2026, 5, 1);

    expect(parseDefaultOverviewRange({ type: "rolling", key: "12m" })).toEqual({ type: "rolling", key: "12m" });
    expect(parseDefaultOverviewRange({ type: "rolling", key: "bogus" })).toEqual(FALLBACK_OVERVIEW_DEFAULT);
    expect(parseDefaultOverviewRange({ type: "season", id: 11 })).toEqual({ type: "season", id: 11 });
    expect(parseDefaultOverviewRange({ type: "season", id: -1 })).toEqual(FALLBACK_OVERVIEW_DEFAULT);
    expect(parseDefaultOverviewRange({ type: "custom", id: "cr-1" })).toEqual({ type: "custom", id: "cr-1" });
    expect(parseDefaultOverviewRange(null)).toEqual(FALLBACK_OVERVIEW_DEFAULT);

    expect(defaultOverviewRangeKey({ type: "rolling", key: "3m" })).toBe("rolling:3m");
    expect(parseDefaultOverviewRangeKey("rolling:3m")).toEqual({ type: "rolling", key: "3m" });
    expect(defaultOverviewRangeKey({ type: "season", id: 11 })).toBe("season:11");
    expect(parseDefaultOverviewRangeKey("season:11")).toEqual({ type: "season", id: 11 });
    expect(defaultOverviewRangeKey({ type: "custom", id: "cr-1" })).toBe("custom:cr-1");
    expect(parseDefaultOverviewRangeKey("custom:cr-1")).toEqual({ type: "custom", id: "cr-1" });

    expect(resolveDefaultOverviewRange({ type: "rolling", key: "all" }, seasons, customs, today)).toMatchObject({
      type: "rolling",
      key: "all",
    });
    expect(resolveDefaultOverviewRange({ type: "season", id: 11 }, seasons, customs, today)).toEqual({
      type: "season",
      id: 11,
      name: "Taper",
      range: { from: "2026-09-01", to: "2026-09-20" },
    });
    expect(resolveDefaultOverviewRange({ type: "custom", id: "cr-1" }, seasons, customs, today)).toEqual({
      type: "custom",
      id: "cr-1",
      name: "Spring Block",
      range: { from: "2026-03-01", to: "2026-05-01" },
    });
    // Missing/deleted season or custom range falls back to Last 6 weeks.
    expect(resolveDefaultOverviewRange({ type: "season", id: 999 }, seasons, customs, today)).toMatchObject({
      type: "rolling",
      key: "6w",
    });
    expect(resolveDefaultOverviewRange({ type: "custom", id: "missing" }, seasons, customs, today)).toMatchObject({
      type: "rolling",
      key: "6w",
    });
  });

  it("lets users choose a rolling range, custom range, season, or phase in GeneralSettings", async () => {
    const seasons: Season[] = [
      mk({ id: 1, name: "2026", kind: "season", start_date: "2026-01-01", end_date: "2026-12-31", sort_order: 10 }),
      mk({ id: 2, name: "Build", kind: "block", parent_id: 1, start_date: "2026-04-01", end_date: "2026-06-30", sort_order: 10 }),
      mk({ id: 3, name: "Peak", kind: "phase", parent_id: 2, start_date: "2026-06-01", end_date: "2026-06-30", sort_order: 10 }),
    ];
    customRanges.set([{ id: "cr-90", name: "Last 90d", kind: "rolling", days: 90 }]);
    vi.spyOn(api, "seasonsList").mockResolvedValue(seasons);

    component = mount(GeneralSettings, { target: host });
    const select = host.querySelector<HTMLSelectElement>('select[aria-label="Default overview view"]')!;
    expect(select).not.toBeNull();

    await vi.waitFor(() => expect(select.querySelector('option[value="season:3"]')).not.toBeNull());
    expect(select.querySelector('option[value="rolling:6w"]')).not.toBeNull();
    expect(select.querySelector('option[value="custom:cr-90"]')).not.toBeNull();
    expect(select.value).toBe("rolling:6w");

    // Pick a phase -> saves preference and updates untouched overview range immediately.
    select.value = "season:3";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await tick();

    expect(get(defaultOverviewRange)).toEqual({ type: "season", id: 3 });
    expect(JSON.parse(localStorage.getItem("harrier.overviewDefaultRange.v1")!)).toEqual({ type: "season", id: 3 });
    expect(get(rangeChoice)).toEqual({
      type: "season",
      id: 3,
      name: "Peak",
      range: { from: "2026-06-01", to: "2026-06-30" },
    });

    // Once user has explicitly picked a range in Overview, changing the setting saves without clobbering current view.
    selectRangeChoice(rolling("3m"));
    select.value = "rolling:12m";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    await tick();

    expect(get(defaultOverviewRange)).toEqual({ type: "rolling", key: "12m" });
    expect(get(rangeChoice)).toMatchObject({ type: "rolling", key: "3m" });
  });
});
