import { describe, expect, it } from "vitest";
import type { Activity, ImportMatch, StagedActivity } from "../src/api/client";
import { NO_FILTERS, describeMatch, describeVerdict, passes, pct, within, worstPct } from "../src/lib/matching";

const same = (over: Partial<ImportMatch> = {}): ImportMatch => ({
  existing: 1,
  kind: "same",
  offset_s: 0,
  extends_s: 0,
  streams: [
    { stream: "hr", diff_pct: 0, seconds: 3600 },
    { stream: "speed", diff_pct: 0.07, seconds: 3600 },
  ],
  conflicts: [],
  ...over,
});

describe("within", () => {
  it("takes close recordings of one session", () => {
    expect(within(same(), 0.1, 60)).toBe(true);
    expect(within(same(), 0.05, 60)).toBe(false);
  });

  it("leaves out conflicts, added time, nothing compared and continuations", () => {
    expect(within(same({ conflicts: ["rpe"] }), 5, 60)).toBe(false);
    expect(within(same({ extends_s: 600 }), 5, 60)).toBe(false);
    expect(within(same({ streams: [] }), 5, 60)).toBe(false);
    expect(within(same({ kind: "continues" }), 5, 60)).toBe(false);
    expect(within(null, 5, 60)).toBe(false);
  });
});

describe("describing matches", () => {
  it("names the streams, differences, extra time and conflicts", () => {
    expect(worstPct(same())).toBe(0.07);
    expect(pct(0.07)).toBe("0.07 %");
    expect(pct(1.25)).toBe("1.3 %");
    expect(describeMatch(same())).toBe("same session, differs by HR 0.0 %, speed 0.07 %");
    expect(describeMatch(same({ extends_s: 600, conflicts: ["rpe", "notes"] }))).toBe(
      "same session, differs by HR 0.0 %, speed 0.07 %; runs 10 min longer; RPE, notes differ",
    );
    expect(describeMatch(same({ kind: "continues", streams: [] }))).toBe("continues it, one after the other");
  });

  it("gives a verdict with the tolerances used and what was added", () => {
    const v = { measured: same(), time_tolerance_s: 60, tolerances: { hr: 1, speed: 2 }, added: ["weight", "stance_time"] };
    expect(describeVerdict(v)).toBe("HR 0.0 % (≤ 1.0 %), speed 0.07 % (≤ 2.0 %), times within 60 s; added weight, stance_time");
    expect(describeVerdict({ ...v, added: [] })).toMatch(/added nothing$/);
  });
});

describe("review filters", () => {
  const library = { id: 1 } as Activity;
  const staged = (id: number, matched: ImportMatch | null, from_library = false): StagedActivity => ({
    activity: { id } as Activity,
    likely_duplicate: matched ? library : null,
    matched,
    from_library,
  });
  const list = [
    staged(1, same()),
    staged(2, same({ streams: [{ stream: "hr", diff_pct: 4, seconds: 3600 }] }), true),
    staged(3, same({ kind: "continues", streams: [] })),
    staged(4, null),
  ];
  const ids = (f: Partial<typeof NO_FILTERS>) => list.filter((s) => passes(s, { ...NO_FILTERS, ...f })).map((s) => s.activity.id);

  it("shows everything by default, or by match", () => {
    expect(ids({})).toEqual([1, 2, 3, 4]);
    expect(ids({ show: "compare" })).toEqual([1, 2, 3]);
    expect(ids({ show: "new" })).toEqual([4]);
    expect(ids({ show: "duplicates" })).toEqual([2]);
  });

  it("narrows to matches that stack or extend", () => {
    expect(ids({ kind: "stack" })).toEqual([1, 2]);
    expect(ids({ kind: "extend" })).toEqual([3]);
  });

  it("narrows to matches within a tolerance, or not, leaving out those with no match", () => {
    expect(ids({ closeness: "within" })).toEqual([1]);
    expect(ids({ closeness: "outside" })).toEqual([2, 3]);
    expect(ids({ closeness: "within", tolerancePct: 5 })).toEqual([1, 2]);
    expect(ids({ closeness: "outside", kind: "stack" })).toEqual([2]);
  });
});
