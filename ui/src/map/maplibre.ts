// MapLibre wrapper: a map with a route line that can be coloured by any
// channel, a hover marker and a highlighted selection.

import { LngLatBounds, Map as MapLibre, Marker, setWorkerUrl } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
import type { GeoJSONSource, StyleSpecification } from "maplibre-gl";
import "maplibre-gl/dist/maplibre-gl.css";
import * as d3 from "d3";
import { api, inTauri } from "../api/client";

// MapLibre finds its worker next to its own module by default, which fails
// once Vite has bundled it (and under the tauri:// scheme). Point it at the
// worker file Vite emits instead.
setWorkerUrl(workerUrl);

/** A plain background, used when no tile style is configured. */
const BLANK: StyleSpecification = {
  version: 8,
  sources: {},
  layers: [{ id: "background", type: "background", paint: { "background-color": "#e8e8e3" } }],
};

export async function mapStyle(): Promise<string | StyleSpecification> {
  if (!inTauri()) return BLANK;
  const url = (await api.settingsGet("map_style_url")) as string | null;
  const key = (await api.settingsGet("map_api_key")) as string | null;
  if (!url) return BLANK;
  return key ? `${url}${url.includes("?") ? "&" : "?"}key=${encodeURIComponent(key)}` : url;
}

export function createMap(container: HTMLElement, style: string | StyleSpecification): MapLibre {
  return new MapLibre({ container, style, attributionControl: { compact: true }, interactive: true });
}

type Coords = [number, number][];

function line(coordinates: Coords): GeoJSON.Feature<GeoJSON.LineString> {
  return { type: "Feature", properties: {}, geometry: { type: "LineString", coordinates } };
}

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

  constructor(private map: MapLibre) {}

  /** Draws (or replaces) the route, coloured by `values` when given. */
  show(coords: Coords, values: (number | null)[] | null, fit = true): void {
    const map = this.map;
    const apply = () => {
      for (const id of ["route", "route-selection"]) if (map.getLayer(id)) map.removeLayer(id);
      for (const id of ["route", "route-selection"]) if (map.getSource(id)) map.removeSource(id);
      map.addSource("route", { type: "geojson", data: line(coords), lineMetrics: true });
      const g = values ? gradient(coords, values) : null;
      map.addLayer({
        id: "route",
        type: "line",
        source: "route",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: g ? { "line-width": 4, "line-gradient": g as never } : { "line-width": 4, "line-color": "#d1495b" },
      });
      map.addSource("route-selection", { type: "geojson", data: line([]) });
      map.addLayer({ id: "route-selection", type: "line", source: "route-selection", paint: { "line-width": 8, "line-color": "#2f6fb0", "line-opacity": 0.6 } });
      if (fit && coords.length > 1) {
        const b = coords.reduce((acc, c) => acc.extend(c), new LngLatBounds(coords[0], coords[0]));
        map.fitBounds(b, { padding: 24, animate: false });
      }
    };
    if (map.isStyleLoaded()) apply();
    else map.once("load", apply);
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

  select(coords: Coords): void {
    const src = this.map.getSource("route-selection") as GeoJSONSource | undefined;
    src?.setData(line(coords));
  }
}
