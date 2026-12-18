import { mount, tick, unmount } from "svelte";
import { get } from "svelte/store";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/api/client";
import type { Activity, ActivityDetail, ActivityFilter, ActivitySearchEntry, Season, SegmentInfo, Sport } from "../src/api/client";
import { activityDate } from "../src/lib/format";
import { staged } from "../src/app/review";
import { routeCandidates, routeCandidatesOnly, sessionSkippedRouteActivities } from "../src/lib/segments";
import { onActions } from "../src/app/actions";
import { activityListLimit, dataVersion, pickedActivities, selectedActivity } from "../src/state/context";
import { groupViews } from "../src/state/groups";
import ActivityList from "../src/views/activities/ActivityList.svelte";

function makeActivity(id: number, date: string, sport: Sport = "bike", name = `Activity ${id}`): Activity {
  return {
    id,
    athlete_id: 1,
    start_utc: `${date}T12:00:00Z`,
    tz_offset_s: 0,
    sport,
    sub_sport: null,
    name,
    duration_s: 3600,
    moving_s: 3500,
    distance_m: 30000,
    ascent_m: 300,
    device: null,
    format: "fit",
    file_hash: null,
    source_path: null,
    rpe: null,
    weight_kg: null,
    workout_zone: null,
    workout_code: null,
    places: [],
    notes_md: "",
    manual: false,
    is_test: false,
  };
}

function makeSeason(overrides: Partial<Season>): Season {
  return {
    id: 1,
    name: "Season",
    kind: "season",
    start_date: "2025-01-01",
    end_date: "2025-12-31",
    parent_id: null,
    colour: "#4e79a7",
    sort_order: 10,
    ...overrides,
  };
}

function makeDetail(activity: Activity): ActivityDetail {
  return {
    activity,
    laps: [],
    metrics: {},
    sets: [],
    test_intervals: [],
    efforts: [],
    channels: [],
  };
}

function filterActivities(all: Activity[], filter: ActivityFilter): Activity[] {
  const sorted = [...all].sort((a, b) => b.start_utc.localeCompare(a.start_utc));
  const matched = sorted.filter((a) => {
    const d = activityDate(a.start_utc, a.tz_offset_s);
    if (filter.text) {
      const hay = [a.name, a.notes_md, a.workout_code ?? "", ...(a.keywords ?? []), ...a.places]
        .join(" ")
        .toLowerCase();
      const words = filter.text.trim().toLowerCase().split(/\s+/).filter(Boolean);
      if (!words.every((w) => hay.includes(w))) return false;
    }
    if (filter.sports?.length && !filter.sports.includes(a.sport)) return false;
    if (filter.sub_sports?.length && (!a.sub_sport || !filter.sub_sports.includes(a.sub_sport))) return false;
    if (filter.rpes?.length && (a.rpe === null || !filter.rpes.includes(Math.round(a.rpe)))) return false;
    if (filter.workout_zones?.length && (a.workout_zone === null || !filter.workout_zones.includes(a.workout_zone)))
      return false;
    if (filter.workout_code && !(a.workout_code ?? "").includes(filter.workout_code)) return false;
    if (filter.tests_only && !a.is_test) return false;
    if (filter.unconfirmed_segments_only && !unconfirmedIds.includes(a.id)) return false;
    if (filter.from && d < filter.from) return false;
    if (filter.to && d > filter.to) return false;
    return true;
  });
  return filter.limit != null ? matched.slice(0, filter.limit) : matched;
}

async function flush(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await tick();
    await Promise.resolve();
  }
}

let unconfirmedIds: number[] = [];

describe("ActivityList", () => {
  let target: HTMLDivElement;
  let instance: Record<string, unknown> | null = null;
  let dataset: Activity[] = [];
  let seasonsData: Season[] = [];

  beforeEach(() => {
    target = document.createElement("div");
    document.body.append(target);
    Element.prototype.scrollIntoView = vi.fn();

    selectedActivity.set(null);
    pickedActivities.set([]);
    activityListLimit.set(3);
    dataVersion.set(0);
    staged.set([]);
    routeCandidates.set(null);
    routeCandidatesOnly.set(false);
    sessionSkippedRouteActivities.set(new Set());

    dataset = [
      makeActivity(1, "2026-06-10", "bike", "Summer Ride 2026"),
      makeActivity(2, "2026-05-01", "run", "Spring Run 2026"),
      makeActivity(3, "2025-08-15", "bike", "Summer Ride 2025"),
      makeActivity(4, "2025-04-20", "run", "Spring Run 2025"),
      makeActivity(5, "2024-09-12", "bike", "Autumn Ride 2024"),
      makeActivity(6, "2024-03-04", "run", "March Run 2024"),
      makeActivity(7, "2018-01-20", "bike", "Winter Base 2018"),
      makeActivity(8, "2018-02-14", "run", "Tempo Phase 2 2018"),
    ];

    seasonsData = [
      makeSeason({ id: 101, name: "2018 Season", kind: "season", start_date: "2018-01-01", end_date: "2018-12-31", sort_order: 10 }),
      makeSeason({ id: 102, name: "Base Block", kind: "block", parent_id: 101, start_date: "2018-01-01", end_date: "2018-03-31", colour: "#59a14f", sort_order: 10 }),
      makeSeason({ id: 103, name: "Phase 1", kind: "phase", parent_id: 102, start_date: "2018-01-01", end_date: "2018-01-31", colour: "#f28e2b", sort_order: 10 }),
      makeSeason({ id: 104, name: "Phase 2", kind: "phase", parent_id: 102, start_date: "2018-02-01", end_date: "2018-02-28", colour: "#f28e2b", sort_order: 20 }),
      makeSeason({ id: 201, name: "2025 Season", kind: "season", start_date: "2025-01-01", end_date: "2025-12-31", sort_order: 20 }),
      makeSeason({ id: 202, name: "Spring Block", kind: "block", parent_id: 201, start_date: "2025-03-01", end_date: "2025-05-31", colour: "#59a14f", sort_order: 10 }),
    ];

    unconfirmedIds = [];
    vi.spyOn(api, "segmentsUnconfirmedActivities").mockImplementation(async () => unconfirmedIds);
    vi.spyOn(api, "listActivities").mockImplementation(async (filter) => filterActivities(dataset, filter));
    vi.spyOn(api, "getActivity").mockImplementation(async (id) => {
      const found = dataset.find((a) => a.id === id);
      if (!found) throw new Error(`missing activity ${id}`);
      return makeDetail(found);
    });
    vi.spyOn(api, "seasonsList").mockImplementation(async () => seasonsData);
    vi.spyOn(api, "workoutCodes").mockResolvedValue([]);
    vi.spyOn(api, "segmentsList").mockResolvedValue([]);
    vi.spyOn(api, "activitySearchIndex").mockResolvedValue([]);
  });

  afterEach(() => {
    if (instance) {
      void unmount(instance);
      instance = null;
    }
    target.remove();
    vi.restoreAllMocks();
  });

  function mountList(openDrawer = true) {
    instance = mount(ActivityList, { target });
    if (openDrawer) {
      const toggle = target.querySelector<HTMLButtonElement>('button[title="Show or hide activity filter dropdowns"]');
      toggle?.click();
    }
  }

  function periodTrigger(): HTMLButtonElement {
    return target.querySelector<HTMLButtonElement>('button[aria-label="Filter by year, season, block, or phase"]')!;
  }

  function periodLabel(): string {
    return periodTrigger().querySelector(".trigger-label")!.textContent!.trim();
  }

  function periodSearch(): HTMLInputElement | null {
    return target.querySelector<HTMLInputElement>('input[aria-label="Search years, seasons, blocks, or phases"]');
  }

  async function pickPeriodOption(key: string) {
    if (!periodSearch()) {
      periodTrigger().click();
      await tick();
    }
    const opt = target.querySelector<HTMLLIElement>(`li[data-option-key="${key}"]`);
    if (!opt) throw new Error(`period option not found: ${key}`);
    opt.click();
    await flush();
  }

  function jumpInput(): HTMLInputElement {
    return target.querySelector<HTMLInputElement>('input[aria-label="Jump to date"]')!;
  }

  function sportSelect(): HTMLSelectElement {
    return target.querySelector<HTMLSelectElement>('select[title="Sport"]')!;
  }

  function renderedIds(): number[] {
    return [...target.querySelectorAll<HTMLLIElement>("li[data-activity-id]")].map((el) =>
      Number(el.dataset.activityId),
    );
  }

  it("resets period selector when jump-to-date is used, and resets jump-to-date when a period is selected", async () => {
    mountList();
    await flush();

    expect(get(selectedActivity)).toBe(1);
    expect(periodLabel()).toBe("All years");
    expect(jumpInput().value).toBe("");
    expect(renderedIds()).toEqual([1, 2, 3]);

    // First select year 2025.
    await pickPeriodOption("year:2025");
    expect(periodLabel()).toBe("2025");
    expect(jumpInput().value).toBe("");
    expect(renderedIds()).toEqual([3, 4]);

    // Now use jump-to-date for a 2024 date: period resets to "All years",
    // target #5 is selected, and list centers on #5.
    const jump = jumpInput();
    jump.value = "2024-09-15";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(get(selectedActivity)).toBe(5);
    expect(periodLabel()).toBe("All years");
    expect(jump.value).toBe("2024-09-15");
    expect(renderedIds()).toEqual([4, 5, 6]);

    // Selecting year 2025 clears jump-to-date back to blank and does not snap back to 2024.
    await pickPeriodOption("year:2025");
    expect(periodLabel()).toBe("2025");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([3, 4]);
    expect(get(selectedActivity)).toBe(5);

    // Selecting "All years" keeps jump-to-date blank and shows newest activities.
    await pickPeriodOption("all");
    expect(periodLabel()).toBe("All years");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("shows Overview seasons, blocks, and phases in hierarchy and searches them (e.g. '2018 pha')", async () => {
    mountList();
    await flush();

    // Open dropdown and verify hierarchy options are shown in tree order with indentation.
    periodTrigger().click();
    await tick();

    const optionKeys = [...target.querySelectorAll<HTMLLIElement>("li[data-option-key]")].map(
      (el) => el.dataset.optionKey,
    );
    expect(optionKeys).toEqual([
      "all",
      "year:2026",
      "year:2025",
      "season:101",
      "season:102",
      "season:103",
      "season:104",
      "season:201",
      "season:202",
    ]);

    // Nested phase has greater indentation than its parent block.
    const blockPad = parseInt(target.querySelector<HTMLLIElement>('li[data-option-key="season:102"]')!.style.paddingLeft, 10);
    const phasePad = parseInt(target.querySelector<HTMLLIElement>('li[data-option-key="season:103"]')!.style.paddingLeft, 10);
    expect(phasePad).toBeGreaterThan(blockPad);

    // Search "2018 pha" -> narrows to 2018 phases with hierarchy breadcrumbs.
    const search = periodSearch()!;
    search.value = "2018 pha";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();

    const matchedKeys = [...target.querySelectorAll<HTMLLIElement>("li[data-option-key]")].map(
      (el) => el.dataset.optionKey,
    );
    expect(matchedKeys).toEqual(["season:103", "season:104"]);
    expect(target.querySelector('li[data-option-key="season:103"] .opt-sub')?.textContent).toContain(
      "2018 Season › Base Block",
    );

    // Press ArrowDown to highlight Phase 2 and Enter to select it.
    search.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    await tick();
    search.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await flush();

    expect(periodSearch()).toBeNull();
    expect(periodLabel()).toBe("Phase 2");
    expect(renderedIds()).toEqual([8]);

    // Selecting a block filters to the whole block's date span (both Jan and Feb 2018 activities).
    await pickPeriodOption("season:102");
    expect(periodLabel()).toBe("Base Block");
    expect(renderedIds()).toEqual([8, 7]);

    // Jump-to-date while a training block is selected resets period back to "All years".
    const jump = jumpInput();
    jump.value = "2024-09-15";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(periodLabel()).toBe("All years");
    expect(jump.value).toBe("2024-09-15");
    expect(get(selectedActivity)).toBe(5);
  });

  it("opens dropdown and seeds search when typing directly on the focused period button, and closes on Escape", async () => {
    mountList();
    await flush();

    periodTrigger().focus();
    periodTrigger().dispatchEvent(new KeyboardEvent("keydown", { key: "2", bubbles: true }));
    await tick();

    const search = periodSearch();
    expect(search).not.toBeNull();
    expect(search!.value).toBe("2");

    // Escape closes the dropdown without modifying the active selection.
    search!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    await tick();
    expect(periodSearch()).toBeNull();
    expect(periodLabel()).toBe("All years");
  });

  it("clears jump-to-date via Clear button or clearing the date input", async () => {
    mountList();
    await flush();

    const jump = jumpInput();
    jump.value = "2024-09-15";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([4, 5, 6]);

    const clearBtn = [...target.querySelectorAll("button")].find((b) => b.textContent === "Clear")!;
    clearBtn.click();
    await flush();

    expect(jump.value).toBe("");
    expect(periodLabel()).toBe("All years");
    expect(renderedIds()).toEqual([1, 2, 3]);

    // Jump again, then clear the date input directly.
    jump.value = "2024-09-15";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([4, 5, 6]);

    jump.value = "";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("keeps user sport/search filters when active activity does not match", async () => {
    mountList();
    await flush();

    const sport = sportSelect();
    sport.value = "run";
    sport.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(sport.value).toBe("run");
    expect(renderedIds()).toEqual([2, 4, 6]);
  });

  it("preserves active sport filter and resets period when jumping to a date", async () => {
    activityListLimit.set(2);
    mountList();
    await flush();

    await pickPeriodOption("year:2026");

    const sport = sportSelect();
    sport.value = "run";
    sport.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([2]);

    const jump = jumpInput();
    jump.value = "2024-10-01";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(get(selectedActivity)).toBe(6);
    expect(sport.value).toBe("run");
    expect(periodLabel()).toBe("All years");
    expect(jump.value).toBe("2024-10-01");
    expect(renderedIds()).toEqual([4, 6]);
  });

  it("auto-locates an externally selected activity, clears jump-to-date, and lets period changes work afterward", async () => {
    mountList();
    await flush();
    expect(renderedIds()).toEqual([1, 2, 3]);

    const jump = jumpInput();
    jump.value = "2025-05-01";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(jump.value).toBe("2025-05-01");

    // External selection selects 2024 activity #6 (not in [3,4,5]).
    selectedActivity.set(6);
    await flush();

    expect(periodLabel()).toBe("2024");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([5, 6]);

    // Afterward, changing back to All years works cleanly without snapping back.
    await pickPeriodOption("all");
    expect(periodLabel()).toBe("All years");
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("auto-locates a pre-selected older activity on mount and still allows changing periods", async () => {
    selectedActivity.set(5);
    mountList();
    await flush();

    expect(periodLabel()).toBe("2024");
    expect(renderedIds()).toEqual([5, 6]);

    await pickPeriodOption("year:2026");
    expect(periodLabel()).toBe("2026");
    expect(renderedIds()).toEqual([1, 2]);
  });

  it("cancels an in-flight locate when the user manually selects a period", async () => {
    let resolveDetail!: (d: ActivityDetail) => void;
    vi.spyOn(api, "getActivity").mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveDetail = resolve;
        }),
    );

    mountList();
    await flush();

    selectedActivity.set(5);
    await tick();

    await pickPeriodOption("year:2025");
    expect(periodLabel()).toBe("2025");

    resolveDetail(makeDetail(dataset.find((a) => a.id === 5)!));
    await flush();

    expect(periodLabel()).toBe("2025");
    expect(renderedIds()).toEqual([3, 4]);
  });

  it("shows and toggles the unconfirmed segments filter button and highlights rows", async () => {
    unconfirmedIds = [2, 5];
    mountList();
    await flush();

    const btn = target.querySelector<HTMLButtonElement>("button.unconfirmed-filter");
    expect(btn?.textContent?.trim()).toBe("Confirm segments (2)");
    expect(target.querySelector('li[data-activity-id="2"]')?.classList.contains("has-unconfirmed")).toBe(true);
    expect(target.querySelector('li[data-activity-id="1"]')?.classList.contains("has-unconfirmed")).toBe(false);

    btn!.click();
    await flush();
    expect(renderedIds()).toEqual([2, 5]);

    btn!.click();
    await flush();
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("highlights activities with pending import merges and filters to them across all pages", async () => {
    staged.set([
      {
        activity: { ...makeActivity(101, "2026-05-01", "run", "GC Spring Run"), format: "goldencheetah" },
        likely_duplicate: dataset.find((a) => a.id === 2)!,
        matched: null,
        from_library: false,
      },
      {
        activity: { ...makeActivity(102, "2018-01-20", "bike", "GC Winter Base"), format: "goldencheetah" },
        likely_duplicate: dataset.find((a) => a.id === 7)!,
        matched: null,
        from_library: false,
      },
    ]);
    mountList();
    await flush();

    const btn = target.querySelector<HTMLButtonElement>("button.pending-merge-filter");
    expect(btn?.textContent?.trim()).toBe("Pending merges (2)");
    expect(target.querySelector('li[data-activity-id="2"]')?.classList.contains("has-pending-merge")).toBe(true);
    expect(target.querySelector('li[data-activity-id="1"]')?.classList.contains("has-pending-merge")).toBe(false);

    // Clicking the filter includes activity 7 even though activityListLimit is 3.
    btn!.click();
    await flush();
    expect(renderedIds()).toEqual([2, 7]);
    expect(btn?.textContent?.trim()).toBe("Showing merge reviews (2)");

    btn!.click();
    await flush();
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("folds filter dropdowns by default and supports expression queries, used workout codes, and AND/OR/XOR", async () => {
    const segs: SegmentInfo[] = [
      {
        id: 50,
        name: "Box Hill",
        sport: "bike",
        sub_sport: null,
        common_sub_sport: null,
        length_m: 2500,
        gain_m: 130,
        avg_grade: 5,
        geometry: {
          polyline: [],
          bounds: { min_lat: 0, min_lon: 0, max_lat: 0, max_lon: 0 },
          start_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
          end_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
          length_m: 2500,
          gain_m: 130,
        },
        effort_count: 2,
        best_s: 360,
        mean_s: 380,
        confirmed: true,
        is_route: false,
      },
      {
        id: 60,
        name: "Surrey Loop",
        sport: "bike",
        sub_sport: null,
        common_sub_sport: null,
        length_m: 40000,
        gain_m: 400,
        avg_grade: 1,
        geometry: {
          polyline: [],
          bounds: { min_lat: 0, min_lon: 0, max_lat: 0, max_lon: 0 },
          start_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
          end_gate: { lat: 0, lon: 0, bearing_deg: 0, radius_m: 25 },
          length_m: 40000,
          gain_m: 400,
        },
        effort_count: 1,
        best_s: 4500,
        mean_s: 4500,
        confirmed: true,
        is_route: true,
      },
    ];
    const index: ActivitySearchEntry[] = [
      { activity_id: 1, streams: ["power", "hr", "gps"], segment_ids: [50, 60] },
      { activity_id: 2, streams: ["hr", "cadence", "gps"], segment_ids: [] },
      { activity_id: 3, streams: ["power", "hr", "cadence"], segment_ids: [50] },
    ];
    dataset[0].rpe = 8;
    dataset[0].workout_code = "5x10min";
    dataset[2].workout_code = "Easy Spin";

    vi.spyOn(api, "segmentsList").mockResolvedValue(segs);
    vi.spyOn(api, "activitySearchIndex").mockResolvedValue(index);
    vi.spyOn(api, "workoutCodes").mockResolvedValue(["5x10min", "Easy Spin"]);

    // Mount with drawer closed: only the search bar and permanent > expr toggle are exposed.
    mountList(false);
    await flush();
    expect(target.querySelector(".filter-drawer")).toBeNull();
    const exprBtn = target.querySelector<HTMLButtonElement>("button.expr-toggle")!;
    expect(exprBtn).not.toBeNull();
    expect(exprBtn.classList.contains("active")).toBe(false);

    // Clicking the permanent > toggle activates expression mode without needing a prefix.
    exprBtn.click();
    await tick();
    expect(exprBtn.classList.contains("active")).toBe(true);
    const search = target.querySelector<HTMLInputElement>("input.search-input")!;
    search.value = 'data(["power", "hr"]) && exists(["rpe", "workout_code"]) && !data("cadence")';
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([1]);

    // Clicking the blue > button toggles back to plain text mode and searches notes_md too.
    dataset[1].notes_md = "Felt calf soreness on the final climb";
    exprBtn.click();
    await tick();
    expect(exprBtn.classList.contains("active")).toBe(false);
    search.value = "calf soreness";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([2]);
    expect(target.querySelector(".note-snippet")?.textContent).toContain("calf soreness");

    // Typing ">" as the first character consumes ">" and turns the existing button blue.
    search.value = ">";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
    expect(exprBtn.classList.contains("active")).toBe(true);
    expect(search.value).toBe("");

    // Pressing Backspace in an empty expr box returns to plain-text mode.
    search.dispatchEvent(new KeyboardEvent("keydown", { key: "Backspace", bubbles: true }));
    await tick();
    expect(exprBtn.classList.contains("active")).toBe(false);

    // Pasting "> expr" also consumes the leading ">" and evaluates the expression.
    search.value = '> ["rpe", "workout_code"].map(s => s.exists).every(Boolean)';
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await flush();
    expect(exprBtn.classList.contains("active")).toBe(true);
    expect(search.value).toBe('["rpe", "workout_code"].map(s => s.exists).every(Boolean)');
    expect(renderedIds()).toEqual([1]);

    // Opening the ? reference drawer lists streams and activity fields.
    target.querySelector<HTMLButtonElement>('button[aria-label="Expression syntax help"]')!.click();
    await tick();
    const helpText = target.querySelector(".help-box")?.textContent ?? "";
    expect(helpText).toContain("power");
    expect(helpText).toContain("workout_code");
    expect(helpText).toContain("exists");

    // Clear search and open filters drawer to verify used workout codes dropdown + XOR combiner.
    search.value = "";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await flush();

    target.querySelector<HTMLButtonElement>('button[title="Show or hide activity filter dropdowns"]')!.click();
    await tick();

    const wcSelect = target.querySelector<HTMLSelectElement>('select[aria-label="Filter by workout code"]')!;
    const wcOptions = [...wcSelect.options].map((o) => o.value);
    expect(wcOptions).toEqual(["", "5x10min", "Easy Spin"]);

    // Filter by Power stream + XOR with Box Hill segment => Copy as > query.
    const powerBtn = [...target.querySelectorAll<HTMLButtonElement>(".chip-btn")].find((b) => b.textContent === "Power")!;
    powerBtn.click();
    await flush();
    expect(renderedIds()).toEqual([1, 3]);

    const segSelect = target.querySelector<HTMLSelectElement>('select[aria-label="Filter by segment"]')!;
    segSelect.value = "50";
    segSelect.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    const segOp = target.querySelector<HTMLSelectElement>('select[aria-label="Combine operator for segment"]')!;
    segOp.value = "xor";
    segOp.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([]);

    const copyBtn = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Copy as > query")!;
    copyBtn.click();
    await flush();
    expect(exprBtn.classList.contains("active")).toBe(true);
    expect(search.value).toBe('data("power") ^ segment("Box Hill")');

    // Expand button opens the floating resizable search editor synced with the live query.
    const expandBtn = target.querySelector<HTMLButtonElement>('button[aria-label="Expand search bar"]')!;
    expandBtn.click();
    await tick();
    const floatInput = target.querySelector<HTMLTextAreaElement>(".floating-search textarea.float-input")!;
    expect(floatInput).not.toBeNull();
    expect(floatInput.value).toBe('data("power") ^ segment("Box Hill")');

    floatInput.value = 'data("power") && !data("cadence")';
    floatInput.dispatchEvent(new Event("input", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([1]);

    // Closing the floating editor keeps the query active.
    target.querySelector<HTMLButtonElement>('.floating-search button[title="Close (Esc)"]')!.click();
    await tick();
    expect(target.querySelector(".floating-search")).toBeNull();
    expect(renderedIds()).toEqual([1]);
  });

  it("prompts to switch to > expression mode when typing rpe.exists in plain-text mode and reloads after RPE edits", async () => {
    mountList(false);
    await flush();

    // User adds RPE to activity #4 and dataVersion bumps.
    dataset[3].rpe = 7;
    dataVersion.update((v) => v + 1);
    await flush();

    const search = target.querySelector<HTMLInputElement>("input.search-input")!;
    const exprBtn = target.querySelector<HTMLButtonElement>("button.expr-toggle")!;
    expect(exprBtn.classList.contains("active")).toBe(false);

    // Typing `rpe.exists` without turning on `>` stays in plain-text mode (0 matches),
    // but surfaces a one-click "Run as > expression" hint.
    search.value = "rpe.exists";
    search.dispatchEvent(new Event("input", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([]);
    const hintBtn = target.querySelector<HTMLButtonElement>(".expr-hint-btn");
    expect(hintBtn).not.toBeNull();

    // Clicking the hint enables `>` expression mode and immediately matches activity #4.
    hintBtn!.click();
    await flush();
    expect(exprBtn.classList.contains("active")).toBe(true);
    expect(renderedIds()).toEqual([4]);
  });

  it("discovers routes and lists only the activities that could become one, across all pages", async () => {
    const candidate = (activity_id: number, matched: number[]) => ({
      activity_id,
      name: `Route ${activity_id}`,
      sport: "bike" as Sport,
      sub_sport: null,
      date: "2026-01-01",
      length_m: 20000,
      gain_m: 100,
      match_count: matched.length,
      matched_activity_ids: matched,
      common_sub_sport: null,
      places: [],
      polyline: [],
    });
    const scan = vi
      .spyOn(api, "segmentsDiscoverRoutes")
      .mockResolvedValue([candidate(3, [3, 5, 7]), candidate(6, [6])]);
    mountList();
    await flush();
    expect(renderedIds()).toEqual([1, 2, 3]);

    target.querySelector<HTMLButtonElement>('button[title^="Scan GPS activities not yet on a route"]')!.click();
    await flush();
    expect(scan).toHaveBeenCalledOnce();
    expect(get(routeCandidatesOnly)).toBe(true);
    // Beyond the 3-row page limit: every candidate activity, newest first.
    expect(renderedIds()).toEqual([3, 5, 6, 7]);
    expect(target.querySelector(".route-candidates-label")!.textContent).toContain("2 (4 activities)");
    const chips = [...target.querySelectorAll("li[data-activity-id] .route-chip")].map((c) => c.textContent?.trim());
    expect(chips).toEqual(["route ×3", "route ×3", "route", "route ×3"]);

    // Skipping a group for the session drops its activities.
    sessionSkippedRouteActivities.set(new Set([6]));
    await flush();
    expect(renderedIds()).toEqual([3, 5, 7]);

    target.querySelector<HTMLButtonElement>('button[aria-label="Stop showing potential routes"]')!.click();
    await flush();
    expect(get(routeCandidatesOnly)).toBe(false);
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("folds a group into one row that opens on its parts", async () => {
    const combined = { ...makeActivity(90, "2026-06-10", "other", "Brick"), sub_sport: "brick", duration_s: 5000 };
    groupViews.set([
      {
        group: {
          id: 4,
          name: "Brick",
          kind: "brick",
          notes_md: "",
          members: [
            { role: "leg", label: null, activity_id: 1, duration_s: null },
            { role: "transition", label: null, activity_id: null, duration_s: 90 },
            { role: "leg", label: "Off the bike", activity_id: 2, duration_s: null },
          ],
          combined_id: 90,
        },
        combined,
        parts: [dataset[0], null, dataset[1]],
      },
    ]);
    selectedActivity.set(3);
    mountList(false);
    await flush();
    // The group stands in for its parts, where the first was.
    expect(renderedIds()).toEqual([90, 3]);
    expect(target.querySelector(".group-row")!.textContent).toContain("Brick");

    // Choosing it shows the whole session and its parts beneath it.
    target.querySelector<HTMLLIElement>(".group-row")!.click();
    await flush();
    expect(get(selectedActivity)).toBe(90);
    expect(renderedIds()).toEqual([90, 1, 2, 3]);
    expect(target.querySelector("li.timed")!.textContent).toContain("1:30");
    expect(target.querySelector('li[data-activity-id="2"]')!.textContent).toContain("Off the bike");

    // Arrow keys step through the parts.
    target.querySelector("ul")!.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true }));
    await flush();
    expect(get(selectedActivity)).toBe(1);
    groupViews.set([]);
  });

  it("picks activities with Cmd- and Shift-click and groups them from the row menu", async () => {
    const ran: string[] = [];
    const off = onActions({ "activity-group": () => ran.push("group") });
    selectedActivity.set(1);
    mountList(false);
    await flush();
    const row = (id: number) => target.querySelector<HTMLLIElement>(`li[data-activity-id="${id}"]`)!;
    const picked = () => [...target.querySelectorAll<HTMLLIElement>("li.picked")].map((li) => Number(li.dataset.activityId));

    row(3).dispatchEvent(new MouseEvent("click", { bubbles: true, metaKey: true }));
    await flush();
    expect(get(pickedActivities)).toEqual([1, 3]);
    expect(picked()).toEqual([1, 3]);

    // Shift-click picks the run from the last click.
    row(1).dispatchEvent(new MouseEvent("click", { bubbles: true, shiftKey: true }));
    await flush();
    expect(get(pickedActivities)).toEqual([1, 2, 3]);

    // Right-clicking a picked row keeps the picks and offers to group them.
    row(2).dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 10, clientY: 20 }));
    await flush();
    const item = [...target.ownerDocument.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((b) =>
      b.textContent?.startsWith("Group 3 activities"),
    )!;
    expect(item.disabled).toBe(false);
    item.click();
    await flush();
    expect(ran).toEqual(["group"]);
    expect(target.ownerDocument.querySelector('[role="menu"]')).toBeNull();

    // A plain click picks just that one again.
    row(2).click();
    await flush();
    expect(get(pickedActivities)).toEqual([]);
    expect(get(selectedActivity)).toBe(2);
    off();
  });
});
