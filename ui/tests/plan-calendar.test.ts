import { describe, expect, it } from "vitest";
import type { PlannedView } from "../src/api/bindings";
import { byDate, daysBetween, parsePlannerPrefs, planPage, planPages, plannedEntries, solveDays } from "../src/lib/plan-calendar";

describe("plan calendar", () => {
  it("lists the days between two dates", () => {
    expect(daysBetween("2026-02-27", "2026-03-02")).toEqual(["2026-02-27", "2026-02-28", "2026-03-01", "2026-03-02"]);
  });

  it("solves four weeks for month views and the setting otherwise", () => {
    expect(solveDays("1mo")).toBe(28);
    expect(solveDays("3mo")).toBe(28);
    expect(solveDays("4w")).toBeNull();
  });

  it("opens on the adaptive plan unless set otherwise", () => {
    expect(planPage(undefined)).toBe("adaptive");
    expect(planPage("nonsense")).toBe("adaptive");
    expect(planPage("manual")).toBe("manual");
    const manualFirst = { adaptive: true, defaultPage: "manual" as const };
    expect(planPage(undefined, manualFirst)).toBe("manual");
    expect(planPage("adaptive", manualFirst)).toBe("adaptive");
    expect(planPages(manualFirst).map((p) => p.page)).toEqual(["manual", "adaptive"]);
  });

  it("offers only the manual planner with the adaptive one off", () => {
    const off = { adaptive: false, defaultPage: "adaptive" as const };
    expect(planPages(off).map((p) => p.page)).toEqual(["manual"]);
    expect(planPage("adaptive", off)).toBe("manual");
    expect(planPage(undefined, off)).toBe("manual");
  });

  it("reads stored preferences, falling back to the defaults", () => {
    expect(parsePlannerPrefs(null, null)).toEqual({ adaptive: true, defaultPage: "adaptive" });
    expect(parsePlannerPrefs(false, "manual")).toEqual({ adaptive: false, defaultPage: "manual" });
    expect(parsePlannerPrefs("yes", "weekly")).toEqual({ adaptive: true, defaultPage: "adaptive" });
  });

  it("keys a day's workouts apart, even the same one twice", () => {
    const view = (date: string, time: string | null, sport: "bike" | "strength") =>
      ({
        planned: { id: null, date, time, workout_id: `builtin:${sport}` },
        workout: { name: sport === "bike" ? "Endurance" : "Gym", sport, items: [] },
        estimate: { duration_s: 5400, distance_m: 0, tss: 70.4, session_rpe_load: 300, intensity_factor: 0.7 },
      }) as unknown as PlannedView;
    const entries = plannedEntries([view("2026-03-02", null, "bike"), view("2026-03-02", "06:30:00", "bike"), view("2026-03-03", null, "strength")]);
    expect(entries.map((e) => e.key)).toEqual(["2026-03-02|builtin:bike|0", "2026-03-02|builtin:bike|1", "2026-03-03|builtin:strength|0"]);
    expect(entries[1].label).toBe("06:30 Endurance");
    expect(entries[0].detail).toBe("1:30:00 · 70");
    expect(entries[2].detail).toBe("1:30:00 · 300");
  });

  it("groups by date", () => {
    const m = byDate([
      { date: "2026-03-02", n: 1 },
      { date: "2026-03-03", n: 2 },
      { date: "2026-03-02", n: 3 },
    ]);
    expect(m.get("2026-03-02")?.map((x) => x.n)).toEqual([1, 3]);
    expect(m.get("2026-03-04")).toBeUndefined();
  });
});
