import { describe, expect, it } from "vitest";
import { projectTrack, svgPath } from "../src/lib/track";

describe("track preview", () => {
  it("fits the track in the box, north up and centred", () => {
    // A square at the equator: 0.01° each way.
    const pts: [number, number][] = [
      [0, 0],
      [0.01, 0],
      [0.01, 0.01],
      [0, 0.01],
    ];
    const xy = projectTrack(pts, 100, 50, 5);
    // Height limits the scale: 40 px for 0.01°, centred horizontally.
    expect(xy[0][0]).toBeCloseTo(30);
    expect(xy[0][1]).toBeCloseTo(45);
    expect(xy[1][1]).toBeCloseTo(5);
    expect(xy[2][0]).toBeCloseTo(70);
  });

  it("draws a path only from two points", () => {
    expect(svgPath([])).toBe("");
    expect(svgPath([[1, 2]])).toBe("");
    expect(svgPath([[1, 2], [3.25, 4]])).toBe("M1.0,2.0L3.3,4.0");
    expect(projectTrack([], 10, 10)).toEqual([]);
    // One point sits in the middle rather than dividing by zero.
    expect(projectTrack([[47, 8]], 10, 10)).toEqual([[5, 5]]);
  });
});
