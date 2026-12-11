import { describe, expect, it } from "vitest";
import type { SavedCpFit, Threshold } from "../src/api/bindings";
import {
  buildCpTimeline,
  cpGroupFoldKey,
  cpModelRank,
  formatActiveSpansRange,
  visibleGroupNumbers,
} from "../src/lib/cp-timeline";

const mkFit = (id: number, model: "extended" | "three_param" | "two_param", cp: number, from: string, to: string): SavedCpFit => ({
  id,
  sport: "bike",
  sub_sport: null,
  created_at: id * 100,
  request: {
    sport: "bike",
    sub_sport: null,
    season_id: null,
    from,
    to,
    source: "all",
    model,
    window_min_s: 3,
    window_max_s: 3600,
    excluded: [],
  },
  fit: {
    model,
    cp,
    w_prime: 20_000,
    pmax: model === "two_param" ? null : 1050,
    aerobic_decay: model === "extended" ? 15 : null,
    r2: 0.99,
    see: 4,
    cp_se: null,
    w_prime_se: null,
    efforts: [],
    warnings: [],
    curve: [],
  },
});

const mkTh = (id: number, valid_from: string, value: number, source: string, kind: "cp" | "w_prime" = "cp"): Threshold => ({
  id,
  sport: "bike",
  sub_sport: null,
  kind,
  value,
  valid_from,
  source,
});

describe("CP timeline unification", () => {
  it("ranks models in preferred order eCP > 3P > 2P > Manual", () => {
    expect(cpModelRank("extended")).toBeLessThan(cpModelRank("three_param"));
    expect(cpModelRank("three_param")).toBeLessThan(cpModelRank("two_param"));
    expect(cpModelRank("two_param")).toBeLessThan(cpModelRank("manual"));
  });

  it("builds piecewise-constant active schedule and separates active vs exploratory and manual entries", () => {
    const fits = [
      mkFit(1, "three_param", 265, "2024-01-01", "2024-12-31"),
      mkFit(2, "extended", 275, "2024-01-01", "2024-12-31"),
      mkFit(3, "extended", 290, "2025-01-01", "2025-12-31"),
    ];
    const thresholds = [
      mkTh(10, "2023-06-01", 250, "manual"),
      mkTh(11, "2024-01-01", 275, "cp_fit:2"),
      mkTh(12, "2024-01-01", 20_000, "cp_fit:2", "w_prime"),
      mkTh(13, "2025-01-01", 290, "cp_fit:3"),
    ];

    const { activeSchedule, entries } = buildCpTimeline(fits, thresholds, "bike", "2025-06-01");
    expect(activeSchedule.map((s) => [s.model, s.cp, s.from, s.to])).toEqual([
      ["manual", 250, "2023-06-01", "2024-01-01"],
      ["extended", 275, "2024-01-01", "2025-01-01"],
      ["extended", 290, "2025-01-01", "2025-06-01"],
    ]);

    // Entry 1 (3P 2024) is exploratory; entry 2 (eCP 2024) comes before it on the same start date!
    const e2024 = entries.filter((e) => e.dataFrom === "2024-01-01");
    expect(e2024.map((e) => [e.model, e.activeFrom])).toEqual([
      ["extended", "2024-01-01"],
      ["three_param", null],
    ]);
    // Manual entry is included and labelled "manual".
    expect(entries.some((e) => e.model === "manual" && e.cp === 250)).toBe(true);
  });

  it("groups overlapping fits without bridging disjoint groups and exposes split-apply targets", () => {
    const fits = [
      mkFit(1, "extended", 270, "2018-01-01", "2018-12-31"),
      mkFit(2, "three_param", 265, "2018-01-01", "2018-12-31"),
      mkFit(3, "extended", 285, "2019-01-01", "2019-12-31"),
      mkFit(4, "three_param", 280, "2019-01-01", "2019-12-31"),
      // Long 2-year fit spanning BOTH 2018 and 2019!
      mkFit(5, "two_param", 275, "2018-01-01", "2019-12-31"),
    ];
    const thresholds = [
      mkTh(10, "2018-01-01", 270, "cp_fit:1"),
      mkTh(11, "2019-01-01", 285, "cp_fit:3"),
    ];

    const { groups } = buildCpTimeline(fits, thresholds, "bike", "2020-01-01");
    // Must stay 2 distinct groups (2018 and 2019), NOT merged into 1 by fit 5!
    expect(groups).toHaveLength(2);
    expect(groups[0].from).toBe("2018-01-01");
    expect(groups[0].to).toBe("2018-12-31");
    expect(groups[1].from).toBe("2019-01-01");
    expect(groups[1].to).toBe("2019-12-31");

    // Fit 5 appears ONLY in the first group (Group 1) and never in Group 2.
    expect(groups[0].entries.map((e) => e.fitId)).toEqual([1, 2, 5]);
    expect(groups[1].entries.map((e) => e.fitId)).toEqual([3, 4]);

    // Fit 5 exposes Group 2 as a split-apply target starting at 2019-01-01.
    const wide = groups[0].entries.find((e) => e.fitId === 5)!;
    expect(wide.spannedLaterGroups).toHaveLength(1);
    expect(wide.spannedLaterGroups[0]).toMatchObject({
      groupIndex: 2,
      startDate: "2019-01-01",
    });

    // Recommended option in each group follows eCP > 3P > 2P.
    expect(groups[0].recommendedKey).toBe("fit:1");
    expect(groups[1].recommendedKey).toBe("fit:3");
  });

  it("numbers only multi-entry groups and formats active date ranges for standalone entries", () => {
    const fits = [
      mkFit(1, "extended", 260, "2022-01-01", "2022-12-31"),
      mkFit(2, "extended", 275, "2023-01-01", "2023-12-31"),
      mkFit(3, "three_param", 270, "2023-01-01", "2023-12-31"),
      mkFit(4, "extended", 290, "2024-01-01", "2024-12-31"),
      mkFit(5, "extended", 300, "2025-01-01", "2025-12-31"),
      mkFit(6, "two_param", 295, "2025-01-01", "2025-12-31"),
    ];
    const thresholds = [
      mkTh(10, "2022-01-01", 260, "cp_fit:1"),
      mkTh(11, "2023-01-01", 275, "cp_fit:2"),
      mkTh(12, "2024-01-01", 290, "cp_fit:4"),
    ];

    const { groups } = buildCpTimeline(fits, thresholds, "bike", "2026-01-01");
    expect(groups).toHaveLength(4);

    // Only multi-entry groups (indices 2 and 4) receive visible group numbers 1 and 2.
    const numbers = visibleGroupNumbers(groups);
    expect(numbers.has(1)).toBe(false);
    expect(numbers.get(2)).toBe(1);
    expect(numbers.has(3)).toBe(false);
    expect(numbers.get(4)).toBe(2);

    // Active range formatting uses explicit end date when superseded, "present" when current, and empty when exploratory.
    expect(formatActiveSpansRange(groups[0].entries[0])).toBe("2022-01-01 – 2023-01-01");
    expect(formatActiveSpansRange(groups[2].entries[0])).toBe("2024-01-01 – present");
    expect(formatActiveSpansRange(groups[3].entries[0])).toBe("");

    // Fold keys are sport-scoped and uniquely identify disjoint groups.
    expect(cpGroupFoldKey("bike", groups[1])).toBe("bike:2023-01-01:2023-12-31");
    expect(cpGroupFoldKey("run", groups[1])).toBe("run:2023-01-01:2023-12-31");
  });
});
