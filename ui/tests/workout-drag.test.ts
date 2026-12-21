import { describe, expect, it } from "vitest";
import type { PreviewStep, StepTarget, TargetScale, WorkoutItem } from "../src/api/bindings";
import {
  applyEdit,
  clockLabel,
  durationForLength,
  editedSteps,
  intensityTicks,
  lengthForDuration,
  meanIf,
  roundTargetValue,
  snapSeconds,
  targetForIntensity,
  targetText,
  timeTicks,
  zonePresets,
} from "../src/lib/workout-drag";
import { blockItem, insertAfter, itemAt, stepItem } from "../src/lib/workouts";

const preview = (path: number[], duration_s: number, ifs = 0.7): PreviewStep => ({
  start_s: 0,
  duration_s,
  intensity: "active",
  if_start: ifs,
  if_end: ifs,
  target: null,
  label: null,
  path,
  scale: null,
});

describe("dragging a step's length", () => {
  it("snaps times finer for short steps", () => {
    expect(snapSeconds(47)).toBe(45);
    expect(snapSeconds(611)).toBe(615);
    expect(snapSeconds(1531)).toBe(1560);
    expect(snapSeconds(1)).toBe(5);
  });

  it("scales distances with the time and snaps them", () => {
    const len = lengthForDuration({ kind: "distance", metres: 1000 }, 240, 360, "run", null);
    expect(len).toEqual({ kind: "distance", metres: 1500 });
    expect(lengthForDuration({ kind: "distance", metres: 100 }, 90, 130, "swim", 25)).toEqual({ kind: "distance", metres: 150 });
    expect(durationForLength({ kind: "distance", metres: 1000 }, len!, 240)).toBe(360);
  });

  it("leaves reps and lap steps alone", () => {
    expect(lengthForDuration({ kind: "reps", reps: 5 }, 20, 40, "strength", null)).toBeNull();
    expect(lengthForDuration({ kind: "open" }, 300, 400, "bike", null)).toBeNull();
  });
});

describe("dragging a step's intensity", () => {
  const percent: StepTarget = { kind: { type: "percent", of: "ftp" }, range: { low: 90, high: 95 }, ramp: false };
  const linear: TargetScale = { kind: "linear", offset: 0, slope: 0.01 };

  it("moves a continuous target keeping its width, rounded as written", () => {
    const t = targetForIntensity(percent, linear, 1.026, "bike");
    expect(t.range).toEqual({ low: 100, high: 105 });
    expect(meanIf(t, linear)).toBeCloseTo(1.025);
  });

  it("steps through levels to the nearest", () => {
    const zone: StepTarget = { kind: { type: "zone", zone_kind: "power" }, range: { low: 2, high: 2 }, ramp: false };
    const levels: TargetScale = {
      kind: "levels",
      levels: [1, 2, 3, 4].map((z) => ({ range: { low: z, high: z }, intensity_factor: 0.3 + 0.2 * z })),
    };
    expect(meanIf(zone, levels)).toBeCloseTo(0.7);
    expect(targetForIntensity(zone, levels, 0.95, "bike").range).toEqual({ low: 3, high: 3 });
    expect(targetForIntensity(zone, levels, 5, "bike").range).toEqual({ low: 4, high: 4 });
  });

  it("rounds watts, paces and speeds as they are written", () => {
    expect(roundTargetValue({ type: "power" }, 212, "bike")).toBe(210);
    expect(1000 / roundTargetValue({ type: "speed" }, 1000 / 271, "run")).toBeCloseTo(270);
    expect(roundTargetValue({ type: "speed" }, 30.2 / 3.6, "bike") * 3.6).toBeCloseTo(30);
  });

  it("writes targets as authored", () => {
    expect(targetText(percent, "bike")).toBe("90–95% FTP");
    expect(targetText({ kind: { type: "zone", zone_kind: "hr" }, range: { low: 2, high: 2 }, ramp: false }, "run")).toBe("Z2 HR");
    expect(targetText({ kind: { type: "power" }, range: { low: 250, high: 250 }, ramp: false }, "bike")).toBe("250 W");
  });
});

describe("drawing and applying an edit", () => {
  const items: WorkoutItem[] = [stepItem(), blockItem(2)];
  const steps = [preview([0], 600), preview([1, 0], 300), preview([1, 1], 120), preview([1, 0], 300), preview([1, 1], 120)];

  it("redraws every repeat of the edited step and lays the steps out again", () => {
    const drawn = editedSteps(steps, { path: [1, 0], durationS: 360, ifShift: 0.1 });
    expect(drawn.map((s) => s.duration_s)).toEqual([600, 360, 120, 360, 120]);
    expect(drawn.map((s) => s.start_s)).toEqual([0, 600, 960, 1080, 1440]);
    expect(drawn[3].if_start).toBeCloseTo(0.8);
    expect(drawn[0].if_start).toBeCloseTo(0.7);
  });

  it("writes the new length and target into the step it repeats", () => {
    const target: StepTarget = { kind: { type: "power" }, range: { low: 300, high: 300 }, ramp: false };
    const out = applyEdit(items, { path: [1, 0], length: { kind: "time", seconds: 360 }, target });
    const step = itemAt(out, [1, 0]);
    expect(step?.type === "step" && step.length).toEqual({ kind: "time", seconds: 360 });
    expect(step?.type === "step" && step.target).toEqual(target);
  });
});

describe("adding steps", () => {
  it("offers a step per zone in the sport's zone kind", () => {
    const bike = zonePresets("bike");
    expect(bike.map((p) => p.step.target?.range.low)).toEqual([1, 2, 3, 4, 5]);
    expect(bike[0].step.target?.kind).toEqual({ type: "zone", zone_kind: "power" });
    expect(bike[0].step.intensity).toBe("recovery");
    expect(zonePresets("run")[2].step.target?.kind).toEqual({ type: "zone", zone_kind: "hr" });
    expect(zonePresets("strength")).toEqual([]);
  });

  it("inserts after a step, inside its block", () => {
    const items: WorkoutItem[] = [stepItem(), blockItem(2)];
    const out = insertAfter(items, [1, 0], { ...stepItem(), label: "new" });
    const block = out[1];
    expect(block.type === "block" && block.items.map((i) => (i.type === "step" ? i.label : null))).toEqual([null, "new", null]);
    expect(insertAfter(items, [0], { ...stepItem(), label: "top" }).map((i) => i.label)).toEqual([null, "top", null]);
  });
});

describe("axes", () => {
  it("ticks time at round spacings", () => {
    expect(timeTicks(3600, 8)).toEqual([0, 600, 1200, 1800, 2400, 3000, 3600]);
    expect(timeTicks(1500, 8)).toEqual([0, 300, 600, 900, 1200, 1500]);
    expect(clockLabel(5400)).toBe("1:30");
  });

  it("ticks intensity every 25 %, or 50 % when tall", () => {
    expect(intensityTicks(1.26)).toEqual([0, 0.25, 0.5, 0.75, 1, 1.25]);
    expect(intensityTicks(2.1)).toEqual([0, 0.5, 1, 1.5, 2]);
  });
});
