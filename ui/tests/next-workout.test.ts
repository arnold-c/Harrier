import { describe, expect, it } from "vitest";
import type { PlannedView } from "../src/api/bindings";
import { nextWorkout, sameNext, settled, todayAndTomorrow } from "../src/lib/next-workout";

const TODAY = "2026-03-10";
const TOMORROW = "2026-03-11";

let nextId = 1;

/** A planned workout on `date`: planned, done (an activity did it) or skipped. */
function planned(date: string, state: "planned" | "done" | "skipped" = "planned"): PlannedView {
  return {
    planned: {
      id: nextId++,
      date,
      status: state === "skipped" ? "skipped" : "planned",
      activity_id: state === "done" ? 42 : null,
    },
    workout: { name: "Intervals", sport: "bike", items: [] },
    library: null,
    linked: false,
    library_newer: false,
    estimate: { duration_s: 3600, distance_m: 0, tss: 60 },
    compliance: null,
  } as unknown as PlannedView;
}

describe("next workout banner", () => {
  it("shows today's workouts still to do", () => {
    const run = planned(TODAY);
    const done = planned(TODAY, "done");
    expect(nextWorkout([done, run, planned(TOMORROW)], TODAY, TOMORROW)).toEqual({ day: "today", date: TODAY, workouts: [run] });
  });

  it("shows tomorrow's once today's are done or skipped", () => {
    const ride = planned(TOMORROW);
    const views = [planned(TODAY, "done"), planned(TODAY, "skipped"), ride, planned(TOMORROW, "skipped")];
    expect(nextWorkout(views, TODAY, TOMORROW)).toEqual({ day: "tomorrow", date: TOMORROW, workouts: [ride] });
  });

  it("shows tomorrow's on a day with nothing planned", () => {
    const ride = planned(TOMORROW);
    expect(nextWorkout([ride], TODAY, TOMORROW)).toEqual({ day: "tomorrow", date: TOMORROW, workouts: [ride] });
  });

  it("shows nothing when neither day has anything left", () => {
    expect(nextWorkout([], TODAY, TOMORROW)).toBeNull();
    expect(nextWorkout([planned(TODAY, "done"), planned(TOMORROW, "skipped")], TODAY, TOMORROW)).toBeNull();
  });

  it("counts a workout with a compliance score as done", () => {
    const scored = { ...planned(TODAY), compliance: { score: 0.9 } } as unknown as PlannedView;
    expect(settled(scored)).toBe(true);
    expect(settled(planned(TODAY))).toBe(false);
  });

  it("knows tomorrow across a month's end", () => {
    expect(todayAndTomorrow(new Date(2026, 2, 31, 23, 30))).toEqual(["2026-03-31", "2026-04-01"]);
  });

  it("leaves an unchanged banner alone", () => {
    const run = planned(TODAY);
    const a = nextWorkout([run], TODAY, TOMORROW);
    expect(sameNext(a, nextWorkout([run], TODAY, TOMORROW))).toBe(true);
    expect(sameNext(a, null)).toBe(false);
  });
});
