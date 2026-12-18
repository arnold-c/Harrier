// MapLibre wrapper: a map with a route line that can be coloured by any
// channel, a hover marker, a highlighted selection, highlighted intervals
// and replay riders.

import { LngLatBounds, Map as MapLibre, Marker, setWorkerUrl } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
import type { GeoJSONSource, StyleSpecification } from "maplibre-gl";
import "maplibre-gl/dist/maplibre-gl.css";
import * as d3 from "d3";
import { api, inTauri } from "../api/client";
import type { Scheme } from "../lib/themes";

// MapLibre finds its worker next to its own module by default, which fails
// once Vite has bundled it (and under the tauri:// scheme). Point it at the
// worker file Vite emits instead.
setWorkerUrl(workerUrl);

const blank = (colour: string): StyleSpecification => ({
  version: 8,
  sources: {},
  layers: [{ id: "background", type: "background", paint: { "background-color": colour } }],
});

/** Plain backgrounds for each colour scheme, used when no tile style is configured. */
const BLANK: Record<Scheme, StyleSpecification> = { light: blank("#e8e8e3"), dark: blank("#2c2c2e") };

/**
 * A Mapbox style as raster tiles from the Static Tiles API. Mapbox vector
 * styles use `mapbox://` sources and Mapbox-only features MapLibre cannot
 * read, and Mapbox's terms tie its vector tiles to its own SDKs; raster
 * tiles work in any map library.
 */
export function mapboxRaster(styleId: string, token: string): StyleSpecification {
  const tiles = `https://api.mapbox.com/styles/v1/${styleId}/tiles/512/{z}/{x}/{y}@2x?access_token=${encodeURIComponent(token)}`;
  return {
    version: 8,
    sources: {
      mapbox: {
        type: "raster",
        tiles: [tiles],
        tileSize: 512,
        maxzoom: 22,
        attribution: '© <a href="https://www.mapbox.com/about/maps/">Mapbox</a> © <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a>',
      },
    },
    layers: [{ id: "mapbox", type: "raster", source: "mapbox" }],
  };
}

/**
 * The map style for a configured URL and key:
 * - `mapbox://styles/<user>/<style>` (or an api.mapbox.com style URL) with a
 *   Mapbox access token: Mapbox raster tiles;
 * - any other style.json URL: used as is, with the key added as `?key=`
 *   (MapTiler, Stadia and similar);
 * - nothing: a plain background for the colour scheme.
 */
export function styleFor(url: string | null, key: string | null, scheme: Scheme = "light"): string | StyleSpecification {
  const u = url?.trim();
  if (!u) return BLANK[scheme];
  const mapbox = /^mapbox:\/\/styles\/([^/?]+\/[^/?]+)/.exec(u) ?? /^https:\/\/api\.mapbox\.com\/styles\/v1\/([^/?]+\/[^/?]+)/.exec(u);
  if (mapbox) return key ? mapboxRaster(mapbox[1], key.trim()) : BLANK[scheme];
  return key ? `${u}${u.includes("?") ? "&" : "?"}key=${encodeURIComponent(key.trim())}` : u;
}

/** The style URL for `scheme`: dark mode's when set, else light mode's. */
export function styleUrlFor(scheme: Scheme, light: string | null, dark: string | null): string | null {
  return scheme === "dark" && dark?.trim() ? dark : light;
}

/** The configured map style for the colour scheme in use (`ctx.theme`). */
export async function mapStyle(scheme: Scheme): Promise<string | StyleSpecification> {
  if (!inTauri()) return BLANK[scheme];
  const [light, dark, key] = (await Promise.all(["map_style_url", "map_style_url_dark", "map_api_key"].map((k) => api.settingsGet(k)))) as (string | null)[];
  return styleFor(styleUrlFor(scheme, light, dark), key, scheme);
}

export function createMap(container: HTMLElement, style: string | StyleSpecification): MapLibre {
  return new MapLibre({ container, style, attributionControl: { compact: true }, interactive: true });
}

type Coords = [number, number][];

function line(coordinates: Coords, properties: Record<string, unknown> = {}): GeoJSON.Feature<GeoJSON.LineString> {
  return { type: "Feature", properties, geometry: { type: "LineString", coordinates } };
}

/** A stretch of the route drawn over it in its own colour. */
export type Highlight = { coords: Coords; colour: string };
/** A dot on the map, such as one effort in a replay. */
export type Rider = { coord: [number, number]; colour: string };

function highlightData(items: Highlight[]): GeoJSON.FeatureCollection {
  return { type: "FeatureCollection", features: items.map((h) => line(h.coords, { colour: h.colour })) };
}

function riderData(items: Rider[]): GeoJSON.FeatureCollection {
  return {
    type: "FeatureCollection",
    features: items.map((r) => ({ type: "Feature", properties: { colour: r.colour }, geometry: { type: "Point", coordinates: r.coord } })),
  };
}

const LAYERS = ["route", "route-emphasis", "route-selection", "route-hovered", "route-highlights", "route-riders"];

/**
 * How strongly the route is drawn: faded when another part of a merge
 * preview gives it, bold when the picked-out part does, and that part's
 * stretch drawn bold over it.
 */
export type RouteEmphasis = { opacity: number; width: number; stretch: Coords };
export const PLAIN_ROUTE: RouteEmphasis = { opacity: 1, width: 4, stretch: [] };

/** Fraction of the line's length at each coordinate, for line-gradient. */
export function progress(coords: Coords): number[] {
  const out = [0];
  let total = 0;
  for (let i = 1; i < coords.length; i++) {
    const [x0, y0] = coords[i - 1];
    const [x1, y1] = coords[i];
    const k = Math.cos(((y0 + y1) / 2) * (Math.PI / 180));
    total += Math.hypot((x1 - x0) * k, y1 - y0);
    out.push(total);
  }
  return total > 0 ? out.map((d) => d / total) : out.map((_, i) => i / Math.max(1, coords.length - 1));
}

/** A line-gradient expression from values at each coordinate. */
export function gradient(coords: Coords, values: (number | null)[], maxStops = 200): unknown[] | null {
  const finite = values.filter((v): v is number => v !== null && Number.isFinite(v));
  if (finite.length < 2) return null;
  const colour = d3.scaleSequential(d3.interpolateTurbo).domain(d3.extent(finite) as [number, number]);
  const p = progress(coords);
  const step = Math.max(1, Math.ceil(coords.length / maxStops));
  const stops: unknown[] = [];
  let last = -1;
  for (let i = 0; i < coords.length; i += step) {
    const v = values[i];
    if (v === null || !Number.isFinite(v) || p[i] <= last) continue;
    stops.push(p[i], colour(v));
    last = p[i];
  }
  if (stops.length < 4) return null;
  return ["interpolate", ["linear"], ["line-progress"], ...stops];
}

export class RouteLayer {
  private marker: Marker | null = null;
  private highlights: Highlight[] = [];
  private riders: Rider[] = [];
  private emphasis: RouteEmphasis = PLAIN_ROUTE;
  private hovered: Coords = [];
  private selected: Coords = [];
  /** What the map is zoomed to besides the whole route, kept for when the route is drawn again. */
  private framed: Coords | null = null;

  constructor(private map: MapLibre) {}

  /** Draws (or replaces) the route, coloured by `values` when given. */
  show(coords: Coords, values: (number | null)[] | null, fit = true): void {
    const map = this.map;
    const apply = () => {
      for (const id of LAYERS) if (map.getLayer(id)) map.removeLayer(id);
      for (const id of LAYERS) if (map.getSource(id)) map.removeSource(id);
      map.addSource("route", { type: "geojson", data: line(coords), lineMetrics: true });
      const g = values ? gradient(coords, values) : null;
      map.addLayer({
        id: "route",
        type: "line",
        source: "route",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: g ? { "line-width": 4, "line-gradient": g as never } : { "line-width": 4, "line-color": "#d1495b" },
      });
      map.addSource("route-emphasis", { type: "geojson", data: line([]) });
      map.addLayer({
        id: "route-emphasis",
        type: "line",
        source: "route-emphasis",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: { "line-width": 6, "line-color": "#d1495b" },
      });
      this.paintEmphasis();
      map.addSource("route-selection", { type: "geojson", data: line(this.selected) });
      map.addLayer({ id: "route-selection", type: "line", source: "route-selection", paint: { "line-width": 8, "line-color": "#2f6fb0", "line-opacity": 0.6 } });
      map.addSource("route-hovered", { type: "geojson", data: line(this.hovered) });
      map.addLayer({
        id: "route-hovered",
        type: "line",
        source: "route-hovered",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: { "line-width": 10, "line-color": "#f5a623", "line-opacity": 0.75 },
      });
      map.addSource("route-highlights", { type: "geojson", data: highlightData(this.highlights) });
      map.addLayer({
        id: "route-highlights",
        type: "line",
        source: "route-highlights",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: { "line-width": 7, "line-color": ["get", "colour"], "line-opacity": 0.85 },
      });
      map.addSource("route-riders", { type: "geojson", data: riderData(this.riders) });
      map.addLayer({
        id: "route-riders",
        type: "circle",
        source: "route-riders",
        paint: { "circle-radius": 6, "circle-color": ["get", "colour"], "circle-stroke-color": "#ffffff", "circle-stroke-width": 2 },
      });
      if (fit) this.fit(this.framed && this.framed.length > 0 ? this.framed : coords, false);
    };
    if (map.isStyleLoaded()) apply();
    else map.once("load", apply);
  }

  /** Zooms the map to some points. */
  fit(coords: Coords, animate = true): void {
    if (coords.length === 0) return;
    const b = coords.reduce((acc, c) => acc.extend(c), new LngLatBounds(coords[0], coords[0]));
    this.map.fitBounds(b, { padding: 32, animate, maxZoom: 17 });
  }

  /** Zooms to `target`, such as the chosen laps, or with null to the whole route `whole`. */
  frame(target: Coords | null, whole: Coords): void {
    this.framed = target && target.length > 0 ? target : null;
    this.fit(this.framed ?? whole);
  }

  /** Draws stretches of the route in their own colours, replacing the last ones. */
  highlight(items: Highlight[]): void {
    this.highlights = items;
    (this.map.getSource("route-highlights") as GeoJSONSource | undefined)?.setData(highlightData(items));
  }

  /** Draws the route as strongly as `e` says, until told otherwise. */
  emphasise(e: RouteEmphasis): void {
    this.emphasis = e;
    this.paintEmphasis();
  }

  private paintEmphasis(): void {
    const map = this.map;
    if (!map.getLayer("route")) return;
    map.setPaintProperty("route", "line-opacity", this.emphasis.opacity);
    map.setPaintProperty("route", "line-width", this.emphasis.width);
    (map.getSource("route-emphasis") as GeoJSONSource | undefined)?.setData(line(this.emphasis.stretch));
  }

  /** Places the replay riders, replacing the last ones. */
  ride(items: Rider[]): void {
    this.riders = items;
    (this.map.getSource("route-riders") as GeoJSONSource | undefined)?.setData(riderData(items));
  }

  hover(coord: [number, number] | null): void {
    if (!coord) {
      this.marker?.remove();
      this.marker = null;
      return;
    }
    if (!this.marker) this.marker = new Marker({ color: "#1d1d1f", scale: 0.6 }).setLngLat(coord).addTo(this.map);
    else this.marker.setLngLat(coord);
  }

  /** Lights up the stretch of a hovered lap, part or segment effort; none with no points. */
  hoverStretch(coords: Coords): void {
    this.hovered = coords;
    (this.map.getSource("route-hovered") as GeoJSONSource | undefined)?.setData(line(coords));
  }

  select(coords: Coords): void {
    this.selected = coords;
    const src = this.map.getSource("route-selection") as GeoJSONSource | undefined;
    src?.setData(line(coords));
  }
}
