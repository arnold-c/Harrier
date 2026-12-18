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

  it("turns Mapbox styles into raster tiles with the token", async () => {
    const { styleFor } = await import("../src/map/maplibre");
    const s = styleFor("mapbox://styles/mapbox/outdoors-v12", "pk.abc") as unknown as { sources: { mapbox: { tiles: string[] } } };
    expect(s.sources.mapbox.tiles[0]).toBe(
      "https://api.mapbox.com/styles/v1/mapbox/outdoors-v12/tiles/512/{z}/{x}/{y}@2x?access_token=pk.abc",
    );
    const https = styleFor("https://api.mapbox.com/styles/v1/me/abc123?fresh=true", "pk.x") as unknown as { sources: { mapbox: { tiles: string[] } } };
    expect(https.sources.mapbox.tiles[0]).toContain("/styles/v1/me/abc123/tiles/");
    expect(styleFor("https://tiles.example/style.json", "k1")).toBe("https://tiles.example/style.json?key=k1");
    expect(typeof styleFor("", null)).toBe("object");
  });

  it("uses dark mode's style in dark mode, else light mode's", async () => {
    const { styleFor, styleUrlFor } = await import("../src/map/maplibre");
    expect(styleUrlFor("light", "https://l", "https://d")).toBe("https://l");
    expect(styleUrlFor("dark", "https://l", "https://d")).toBe("https://d");
    expect(styleUrlFor("dark", "https://l", " ")).toBe("https://l");
    expect(styleUrlFor("dark", "https://l", null)).toBe("https://l");
    // Without a style, a plain background in the scheme's colours.
    const background = (s: unknown) => (s as { layers: { paint: Record<string, string> }[] }).layers[0].paint["background-color"];
    expect(background(styleFor(null, null, "dark"))).not.toBe(background(styleFor(null, null, "light")));
  });
});
