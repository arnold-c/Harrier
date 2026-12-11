import { mount, tick, unmount } from "svelte";
import { get } from "svelte/store";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/api/client";
import type { Activity, ActivityDetail, ActivityFilter, Sport } from "../src/api/client";
import { activityDate } from "../src/lib/format";
import { activityListLimit, dataVersion, selectedActivity } from "../src/state/context";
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
    if (filter.text && !a.name.toLowerCase().includes(filter.text.toLowerCase())) return false;
    if (filter.sports?.length && !filter.sports.includes(a.sport)) return false;
    if (filter.sub_sports?.length && (!a.sub_sport || !filter.sub_sports.includes(a.sub_sport))) return false;
    if (filter.rpes?.length && (a.rpe === null || !filter.rpes.includes(Math.round(a.rpe)))) return false;
    if (filter.workout_zones?.length && (a.workout_zone === null || !filter.workout_zones.includes(a.workout_zone)))
      return false;
    if (filter.workout_code && !(a.workout_code ?? "").includes(filter.workout_code)) return false;
    if (filter.tests_only && !a.is_test) return false;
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

describe("ActivityList", () => {
  let target: HTMLDivElement;
  let instance: Record<string, unknown> | null = null;
  let dataset: Activity[] = [];

  beforeEach(() => {
    target = document.createElement("div");
    document.body.append(target);
    Element.prototype.scrollIntoView = vi.fn();

    selectedActivity.set(null);
    activityListLimit.set(3);
    dataVersion.set(0);

    dataset = [
      makeActivity(1, "2026-06-10", "bike", "Summer Ride 2026"),
      makeActivity(2, "2026-05-01", "run", "Spring Run 2026"),
      makeActivity(3, "2025-08-15", "bike", "Summer Ride 2025"),
      makeActivity(4, "2025-04-20", "run", "Spring Run 2025"),
      makeActivity(5, "2024-09-12", "bike", "Autumn Ride 2024"),
      makeActivity(6, "2024-03-04", "run", "March Run 2024"),
    ];

    vi.spyOn(api, "listActivities").mockImplementation(async (filter) => filterActivities(dataset, filter));
    vi.spyOn(api, "getActivity").mockImplementation(async (id) => {
      const found = dataset.find((a) => a.id === id);
      if (!found) throw new Error(`missing activity ${id}`);
      return makeDetail(found);
    });
    vi.spyOn(api, "workoutCodes").mockResolvedValue([]);
  });

  afterEach(() => {
    if (instance) {
      void unmount(instance);
      instance = null;
    }
    target.remove();
    vi.restoreAllMocks();
  });

  function mountList() {
    instance = mount(ActivityList, { target });
  }

  function yearSelect(): HTMLSelectElement {
    return target.querySelector<HTMLSelectElement>('select[aria-label="Filter by year"]')!;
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

  it("resets year selector when jump-to-date is used, and resets jump-to-date when year is selected", async () => {
    mountList();
    await flush();

    expect(get(selectedActivity)).toBe(1);
    expect(yearSelect().value).toBe("");
    expect(jumpInput().value).toBe("");
    expect(renderedIds()).toEqual([1, 2, 3]);

    // First select a specific year (2025).
    const yr = yearSelect();
    yr.value = "2025";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(yr.value).toBe("2025");
    expect(jumpInput().value).toBe("");
    expect(renderedIds()).toEqual([3, 4]);

    // Now use jump-to-date for a 2024 date: year must reset to default ("All years"),
    // target #5 is selected, and list centers on #5 without locking to a single year.
    const jump = jumpInput();
    jump.value = "2024-09-15";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(get(selectedActivity)).toBe(5);
    expect(yr.value).toBe("");
    expect(jump.value).toBe("2024-09-15");
    expect(renderedIds()).toEqual([4, 5, 6]);

    // Selecting a year (2025) clears jump-to-date back to blank and does not snap back to 2024.
    yr.value = "2025";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(yr.value).toBe("2025");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([3, 4]);
    // Active activity remains unchanged until the user picks another one.
    expect(get(selectedActivity)).toBe(5);

    // Selecting "All years" keeps jump-to-date blank and shows newest activities.
    yr.value = "";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(yr.value).toBe("");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([1, 2, 3]);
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

    // Clear button appears when jump-to-date is active and resets back to newest activities.
    const clearBtn = [...target.querySelectorAll("button")].find((b) => b.textContent === "Clear")!;
    clearBtn.click();
    await flush();

    expect(jump.value).toBe("");
    expect(yearSelect().value).toBe("");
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

    // Active activity is #1 (bike). Filtering by run must keep the run filter.
    const sport = sportSelect();
    sport.value = "run";
    sport.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(sport.value).toBe("run");
    expect(renderedIds()).toEqual([2, 4, 6]);
  });

  it("preserves active sport filter and resets year when jumping to a date", async () => {
    activityListLimit.set(2);
    mountList();
    await flush();

    const yr = yearSelect();
    yr.value = "2026";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    const sport = sportSelect();
    sport.value = "run";
    sport.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(renderedIds()).toEqual([2]);

    // Jump to a 2024 date while filtered to runs + 2026: resets year to "", keeps "run", selects #6.
    const jump = jumpInput();
    jump.value = "2024-10-01";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(get(selectedActivity)).toBe(6);
    expect(sport.value).toBe("run");
    expect(yr.value).toBe("");
    expect(jump.value).toBe("2024-10-01");
    expect(renderedIds()).toEqual([4, 6]);
  });

  it("auto-locates an externally selected activity, clears jump-to-date, and lets year changes work afterward", async () => {
    mountList();
    await flush();
    expect(renderedIds()).toEqual([1, 2, 3]);

    // Start from a jump-to-date in 2025.
    const jump = jumpInput();
    jump.value = "2025-05-01";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(jump.value).toBe("2025-05-01");

    // External selection (e.g. from SearchPalette, Calendar, or nav history) selects 2024 activity #6 (not in [3,4,5]).
    selectedActivity.set(6);
    await flush();

    expect(yearSelect().value).toBe("2024");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([5, 6]);

    // Afterward, changing year back to All years works cleanly without snapping back.
    const yr = yearSelect();
    yr.value = "";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(yr.value).toBe("");
    expect(renderedIds()).toEqual([1, 2, 3]);
  });

  it("auto-locates a pre-selected older activity on mount and still allows changing years", async () => {
    selectedActivity.set(5);
    mountList();
    await flush();

    expect(yearSelect().value).toBe("2024");
    expect(renderedIds()).toEqual([5, 6]);

    const yr = yearSelect();
    yr.value = "2026";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(yr.value).toBe("2026");
    expect(renderedIds()).toEqual([1, 2]);
  });

  it("can jump back to the already-active activity after switching away to another year", async () => {
    mountList();
    await flush();

    const jump = jumpInput();
    jump.value = "2024-09-15";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(get(selectedActivity)).toBe(5);
    expect(yearSelect().value).toBe("");
    expect(renderedIds()).toEqual([4, 5, 6]);

    // Switch away to 2026 (resets jump-to-date to blank).
    const yr = yearSelect();
    yr.value = "2026";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(yr.value).toBe("2026");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([1, 2]);

    // Jump to another date that resolves to the same active activity (#5): resets year to "".
    jump.value = "2024-09-12";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(yr.value).toBe("");
    expect(jump.value).toBe("2024-09-12");
    expect(renderedIds()).toEqual([4, 5, 6]);

    // And switching away again still works.
    yr.value = "2026";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(yr.value).toBe("2026");
    expect(jump.value).toBe("");
    expect(renderedIds()).toEqual([1, 2]);
  });

  it("cancels an in-flight locate when the user manually changes the year selector", async () => {
    let resolveDetail!: (d: ActivityDetail) => void;
    vi.spyOn(api, "getActivity").mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveDetail = resolve;
        }),
    );

    mountList();
    await flush();

    // Trigger an external selection whose detail lookup stays in flight.
    selectedActivity.set(5);
    await tick();

    // Before getActivity resolves, the user explicitly picks 2025.
    const yr = yearSelect();
    yr.value = "2025";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();
    expect(yr.value).toBe("2025");

    // Now the stale getActivity resolves: it must NOT override the user's 2025 choice.
    resolveDetail(makeDetail(dataset.find((a) => a.id === 5)!));
    await flush();

    expect(yr.value).toBe("2025");
    expect(renderedIds()).toEqual([3, 4]);
  });

  it("handles jumping to a date earlier than the oldest activity while keeping year at default", async () => {
    mountList();
    await flush();

    const yr = yearSelect();
    yr.value = "2026";
    yr.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    const jump = jumpInput();
    jump.value = "2020-01-01";
    jump.dispatchEvent(new Event("input", { bubbles: true }));
    jump.dispatchEvent(new Event("change", { bubbles: true }));
    await flush();

    expect(get(selectedActivity)).toBe(6);
    expect(yr.value).toBe("");
    expect(jump.value).toBe("2020-01-01");
    expect(renderedIds()).toEqual([4, 5, 6]);
  });
});
