import { describe, expect, it } from "vitest";
import type { LibraryWorkout, WorkoutItem } from "../src/api/bindings";
import {
  appendAt,
  blockItem,
  filterWorkouts,
  groupBySport,
  lengthText,
  moveAt,
  newWorkout,
  parseClock,
  plannedPatch,
  removeAt,
  sameWorkout,
  resolvedText,
  stepItem,
  updateAt,
} from "../src/lib/workouts";

const labels = (items: WorkoutItem[]): unknown[] =>
  items.map((i) => (i.type === "step" ? i.label : [i.label, labels(i.items)]));

describe("workout step tree", () => {
  const tree: WorkoutItem[] = [
    { ...stepItem(), label: "a" },
    { ...blockItem(3, [{ ...stepItem(), label: "b" }, { ...stepItem(), label: "c" }]), label: "B" },
  ];

  it("updates, removes, appends and moves by path", () => {
    const renamed = updateAt(tree, [1, 0], (i) => ({ ...i, label: "x" }));
    expect(labels(renamed)).toEqual(["a", ["B", ["x", "c"]]]);
    expect(labels(tree)).toEqual(["a", ["B", ["b", "c"]]]);
    expect(labels(removeAt(tree, [1, 1]))).toEqual(["a", ["B", ["b"]]]);
    expect(labels(appendAt(tree, [1], { ...stepItem(), label: "d" }))).toEqual(["a", ["B", ["b", "c", "d"]]]);
    expect(labels(appendAt(tree, [], { ...stepItem(), label: "z" }))).toEqual(["a", ["B", ["b", "c"]], "z"]);
    expect(labels(moveAt(tree, [1, 1], -1))).toEqual(["a", ["B", ["c", "b"]]]);
    expect(labels(moveAt(tree, [0], -1))).toEqual(labels(tree));
  });
});

describe("workout labels", () => {
  it("formats lengths and resolved targets", () => {
    expect(lengthText({ kind: "time", seconds: 600 })).toBe("10:00");
    expect(lengthText({ kind: "distance", metres: 5000 })).toBe("5 km");
    expect(lengthText({ kind: "distance", metres: 400 })).toBe("400 m");
    expect(lengthText({ kind: "open" })).toBe("lap");
    expect(resolvedText({ measure: "power", range: { low: 200, high: 250 }, ramp: false }, "bike")).toBe("200–250 W");
    expect(resolvedText({ measure: "speed", range: { low: 1000 / 280, high: 1000 / 260 }, ramp: false }, "run")).toBe(
      "4:20–4:40 /km",
    );
    expect(resolvedText({ measure: "power", range: { low: 100, high: 200 }, ramp: true }, "bike")).toBe("100 → 200 W");
    expect(resolvedText({ measure: "rir", range: { low: 1, high: 2 }, ramp: false }, "strength")).toBe("RIR 1–2");
    expect(parseClock("4:30")).toBe(270);
    expect(parseClock("1:00:00")).toBe(3600);
    expect(parseClock("4:x")).toBeNull();
  });
});

describe("planned workouts", () => {
  it("compares workouts by content and applies the day's fields", () => {
    const a = newWorkout("bike").workout;
    const reordered = JSON.parse(JSON.stringify({ items: a.items, sport: a.sport, name: a.name, description: a.description, sub_sport: a.sub_sport, pool_length_m: a.pool_length_m }));
    expect(sameWorkout(a, reordered)).toBe(true);
    expect(sameWorkout(a, { ...a, name: "other" })).toBe(false);
    const p = { id: 3, date: "2026-05-01", time: null, status: "planned" as const };
    expect(plannedPatch(p, { date: "2026-05-02", time: "06:30", notes: "easy", skipped: true })).toEqual({
      id: 3,
      date: "2026-05-02",
      time: "06:30:00",
      notes: "easy",
      status: "skipped",
    });
  });
});

describe("workout library", () => {
  const lib = (name: string, sport: LibraryWorkout["workout"]["sport"], builtin: boolean, tags: string[] = []) => ({
    ...newWorkout(sport),
    id: name,
    builtin,
    tags,
    workout: { ...newWorkout(sport).workout, name },
  });
  const all = [lib("Threshold 2×20", "bike", true, ["threshold"]), lib("My threshold", "bike", false), lib("Easy run", "run", true)];

  it("filters by words and sport and groups custom first", () => {
    expect(filterWorkouts(all, "threshold", null).map((w) => w.id)).toEqual(["Threshold 2×20", "My threshold"]);
    expect(filterWorkouts(all, "", "run").map((w) => w.id)).toEqual(["Easy run"]);
    const groups = groupBySport(all);
    expect(groups.map(([s]) => s)).toEqual(["bike", "run"]);
    expect(groups[0][1][0].id).toBe("My threshold");
  });

  it("puts variants right after the workout they vary", () => {
    const indoor = { ...lib("Easy indoor", "bike", true), variant_of: "Threshold 2×20", variant: "Indoor" };
    const order = groupBySport([indoor, ...all])[0][1].map((w) => w.id);
    expect(order).toEqual(["My threshold", "Threshold 2×20", "Easy indoor"]);
  });
});
