import { describe, expect, it, vi } from "vitest";

// MapLibre needs WebGL; only the pure helpers are tested here.
vi.mock("maplibre-gl", () => ({ Map: class {}, Marker: class {}, LngLatBounds: class {}, setWorkerUrl: () => {} }));
vi.mock("maplibre-gl/dist/maplibre-gl-worker.mjs?url", () => ({ default: "worker.mjs" }));
vi.mock("maplibre-gl/dist/maplibre-gl.css", () => ({}));

describe("route colouring", () => {
  it("measures progress along the line", async () => {
    const { progress } = await import("../src/map/maplibre");
    const p = progress([[0, 0], [0, 1], [0, 3]]);
    expect(p[0]).toBe(0);
    expect(p[1]).toBeCloseTo(1 / 3);
    expect(p[2]).toBe(1);
  });

  it("builds a line-gradient with increasing stops", async () => {
    const { gradient } = await import("../src/map/maplibre");
    const coords: [number, number][] = Array.from({ length: 10 }, (_, i) => [i, 0]);
    const g = gradient(coords, coords.map((_, i) => i))!;
    expect(g.slice(0, 3)).toEqual(["interpolate", ["linear"], ["line-progress"]]);
    const stops = g.slice(3).filter((_, i) => i % 2 === 0) as number[];
    expect(stops.every((s, i) => i === 0 || s > stops[i - 1])).toBe(true);
    expect(gradient(coords, coords.map(() => null))).toBeNull();
  });
});
