import { describe, expect, it } from "vitest";
import type { SavedCpFit, Threshold } from "../src/api/bindings";
import { buildCpTimeline, cpModelRank } from "../src/lib/cp-timeline";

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
});
