import { describe, expect, it } from "vitest";
import {
  liftingFileName,
  liftingSummary,
  mondayOf,
  newPhase,
  newSlot,
  newSpec,
  copyName,
  findTemplate,
  moveToWeek,
  rotationGroups,
  runsIn,
  withCycle,
  parsePattern,
  phaseMarks,
  planEnd,
  slotOf,
  startForEnd,
  templateKind,
  weekdayOf,
  weeksOf,
} from "../src/lib/plans";

describe("plan helpers", () => {
  it("reads week patterns", () => {
    expect(parsePattern("1, 1,1 ,0.6")).toEqual([1, 1, 1, 0.6]);
    expect(parsePattern("1, x")).toBeNull();
    expect(parsePattern(" ")).toBeNull();
  });

  it("runs a plan's weeks from its start day like the backend", () => {
    // 2026-03-04 is a Wednesday.
    expect(mondayOf("2026-03-04")).toBe("2026-03-02");
    expect(weekdayOf("2026-03-04")).toBe(2);
    expect(weekdayOf("2026-03-08")).toBe(6);
    const spec = { ...newSpec(), phases: [{ ...newPhase(), weeks: 5 }, { ...newPhase("taper"), weeks: 1, pattern: [0.5] }] };
    expect(planEnd(spec, "2026-03-04")).toBe("2026-04-14");
    expect(startForEnd(spec, "2026-04-09")).toBe("2026-02-27");
    expect(planEnd(spec, startForEnd(spec, "2026-04-09"))).toBe("2026-04-09");
    const weeks = weeksOf(spec, "2026-03-04");
    expect(weeks.length).toBe(6);
    expect(weeks[3]).toEqual({ start: "2026-03-25", phase: "Base", factor: 0.6 });
    expect(weeks[5].phase).toBe("Taper");
  });

  it("marks where phases start and their easier weeks", () => {
    const spec = { ...newSpec(), phases: [{ ...newPhase(), weeks: 4, name: "Base" }, { ...newPhase("build"), weeks: 2, pattern: [1] }] };
    expect(phaseMarks(spec, "2026-03-04")).toEqual([
      { date: "2026-03-04", text: "Base starts" },
      { date: "2026-03-25", text: "recovery week ×0.6" },
      { date: "2026-04-01", text: "Build starts" },
    ]);
  });

  it("tells built-in, edited built-in and custom templates apart", () => {
    const spec = newSpec();
    const builtin = { id: "builtin:x", builtin: true, spec };
    const over = { id: "7", builtin: false, replaces: "builtin:x", spec };
    const mine = { id: "8", builtin: false, spec };
    expect([builtin, over, mine].map(templateKind)).toEqual(["built-in", "edited built-in", "custom"]);
    expect(findTemplate([over, mine], "builtin:x")).toBe(over);
    expect(findTemplate([over, mine], "8")).toBe(mine);
    expect(findTemplate([over, mine], null)).toBeUndefined();
  });

  it("offers a copy's name unless the draft was renamed", () => {
    expect(copyName("Base 12", "Base 12")).toBe("Base 12 (copy)");
    expect(copyName("Base 12", "My base")).toBe("My base");
    expect(copyName("Base 12", " ")).toBe("Base 12 (copy)");
  });

  it("finds the slot a laid-out workout came from", () => {
    const base = { ...newPhase(), weeks: 2, slots: [newSlot("a", 1), { ...newSlot("a", 1), time: "18:00:00" }, newSlot("b", 5)] };
    const build = { ...newPhase("build"), weeks: 1, slots: [newSlot("b", 5)] };
    const spec = { ...newSpec(), phases: [base, build] };
    // From Wednesday 2026-03-04, so weeks run Wednesday to Tuesday.
    expect(slotOf(spec, "2026-03-04", "2026-03-07", "b", null)).toEqual({ phase: 0, slot: 2 });
    expect(slotOf(spec, "2026-03-04", "2026-03-10", "a", null)).toEqual({ phase: 0, slot: 0 });
    expect(slotOf(spec, "2026-03-04", "2026-03-10", "a", "18:00:00")).toEqual({ phase: 0, slot: 1 });
    expect(slotOf(spec, "2026-03-04", "2026-03-14", "b", null)).toEqual({ phase: 0, slot: 2 });
    expect(slotOf(spec, "2026-03-04", "2026-03-21", "b", null)).toEqual({ phase: 1, slot: 0 });
    expect(slotOf(spec, "2026-03-04", "2026-03-21", "a", null)).toBeNull();
    expect(slotOf(spec, "2026-03-04", "2026-03-28", "b", null)).toBeNull();
    expect(slotOf(spec, "2026-03-04", "2026-03-01", "b", null)).toBeNull();
  });

  it("rotates slots within a phase like the backend", () => {
    const phase = { ...newPhase(), weeks: 4, cycle: 2, slots: [newSlot("a", 1, 1), newSlot("x", 1, 2), newSlot("b", 5)] };
    const weeks = (i: number) => [0, 1, 2, 3].filter((w) => runsIn(phase, phase.slots[i], w));
    expect(weeks(0)).toEqual([0, 2]);
    expect(weeks(1)).toEqual([1, 3]);
    expect(weeks(2)).toEqual([0, 1, 2, 3]);
    expect(rotationGroups(phase).map((g) => [g.label, g.slots])).toEqual([
      ["Every week", [2]],
      ["Week 1", [0]],
      ["Week 2", [1]],
    ]);
    // Back to every week: one group, and the weeks no longer apply.
    const weekly = withCycle(phase, 1);
    expect(rotationGroups(weekly).map((g) => g.slots)).toEqual([[0, 1, 2]]);
    expect(weekly.slots.map((s) => s.week)).toEqual([null, null, null]);
    expect(runsIn(weekly, weekly.slots[1], 0)).toBe(true);
    // Starting a rotation puts every slot in week 1.
    expect(withCycle(weekly, 2).slots.map((s) => s.week)).toEqual([1, 1, 1]);
    // A longer rotation keeps every slot where it is; a shorter one moves weeks past it to week 1.
    expect(withCycle(phase, 3).slots.map((s) => s.week)).toEqual([1, 2, null]);
    const three = { ...phase, cycle: 3, slots: [newSlot("y", 0, 3), newSlot("a", 1, 2), newSlot("b", 5)] };
    expect(withCycle(three, 2).slots.map((s) => s.week)).toEqual([1, 2, null]);
    expect(withCycle(phase, 0).cycle).toBe(1);
  });

  it("moves slots to another week of the rotation", () => {
    const phase = { ...newPhase(), cycle: 2, slots: [newSlot("a", 1, 1), newSlot("b", 2, 1), newSlot("c", 3)] };
    expect(moveToWeek(phase, [0, 2], 2).slots.map((s) => s.week)).toEqual([2, 1, 2]);
    expect(moveToWeek(phase, [1], null).slots.map((s) => s.week)).toEqual([1, null, null]);
    expect(moveToWeek(phase, [], 2)).toEqual(phase);
  });

  it("finds a rotated slot only in its weeks", () => {
    const base = { ...newPhase(), weeks: 4, cycle: 2, slots: [newSlot("a", 1, 1), newSlot("a", 1, 2)] };
    const spec = { ...newSpec(), phases: [base] };
    // From Monday 2026-03-02: Tuesdays 3, 10, 17 March are weeks 0, 1, 2.
    expect(slotOf(spec, "2026-03-02", "2026-03-03", "a", null)).toEqual({ phase: 0, slot: 0 });
    expect(slotOf(spec, "2026-03-02", "2026-03-10", "a", null)).toEqual({ phase: 0, slot: 1 });
    expect(slotOf(spec, "2026-03-02", "2026-03-17", "a", null)).toEqual({ phase: 0, slot: 0 });
  });

  it("names and sums up lifting exports", () => {
    expect(liftingFileName("Spring: gym/run", "opengym")).toBe("Spring- gym-run (openGym).json");
    expect(liftingFileName("  ", "liftosaur")).toBe("Plan (Liftosaur).json");
    const text = liftingSummary({ path: "/x/p.json", weeks: 1, sessions: 2, notes: ["No plank."] }, "liftosaur");
    expect(text.split("\n\n")).toEqual([
      "2 sessions over 1 week, saved to /x/p.json.",
      "No plank.",
      "In Liftosaur: Settings → Import program from JSON file.",
    ]);
  });
});
