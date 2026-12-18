import { describe, expect, it } from "vitest";
import type { PlannedView } from "../src/api/bindings";
import { byDate, daysBetween, planPage, plannedEntries, shiftSpan, solveDays, spanRange } from "../src/lib/plan-calendar";

describe("plan calendar", () => {
  it("shows two weeks from the anchor, or whole weeks covering its month", () => {
    // 2026-03-04 is a Wednesday.
    expect(spanRange("2026-03-04", "2w", "mon")).toEqual({ from: "2026-03-04", to: "2026-03-17" });
    expect(spanRange("2026-03-04", "1mo", "mon")).toEqual({ from: "2026-02-23", to: "2026-04-05" });
    expect(daysBetween("2026-02-27", "2026-03-02")).toEqual(["2026-02-27", "2026-02-28", "2026-03-01", "2026-03-02"]);
  });

  it("steps by two weeks or a month", () => {
    expect(shiftSpan("2026-03-04", "2w", 1)).toBe("2026-03-18");
    expect(shiftSpan("2026-03-04", "2w", -1)).toBe("2026-02-18");
    expect(shiftSpan("2026-03-04", "1mo", 1)).toBe("2026-04-01");
  });

  it("solves four weeks for a month and the setting otherwise", () => {
    expect(solveDays("1mo")).toBe(28);
    expect(solveDays("2w")).toBeNull();
  });

  it("opens on the adaptive plan", () => {
    expect(planPage(undefined)).toBe("adaptive");
    expect(planPage("nonsense")).toBe("adaptive");
    expect(planPage("manual")).toBe("manual");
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
