import { describe, expect, it } from "vitest";
import { mondayOf, newPhase, newSpec, parsePattern, planEnd, startForEnd, weeksOf } from "../src/lib/plans";

describe("plan helpers", () => {
  it("reads week patterns", () => {
    expect(parsePattern("1, 1,1 ,0.6")).toEqual([1, 1, 1, 0.6]);
    expect(parsePattern("1, x")).toBeNull();
    expect(parsePattern(" ")).toBeNull();
  });

  it("dates plans by Monday weeks like the backend", () => {
    // 2026-03-04 is a Wednesday.
    expect(mondayOf("2026-03-04")).toBe("2026-03-02");
    const spec = { ...newSpec(), phases: [{ ...newPhase(), weeks: 5 }, { ...newPhase("taper"), weeks: 1, pattern: [0.5] }] };
    expect(planEnd(spec, "2026-03-04")).toBe("2026-04-12");
    expect(startForEnd(spec, "2026-04-09")).toBe("2026-03-02");
    const weeks = weeksOf(spec, "2026-03-04");
    expect(weeks.length).toBe(6);
    expect(weeks[3]).toEqual({ monday: "2026-03-23", phase: "Base", factor: 0.6 });
    expect(weeks[5].phase).toBe("Taper");
  });
});
