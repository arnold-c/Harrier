// The route map: the simplified route coloured by a channel, linked to the
// plots through the shared hover and selection.

import type { Map as MapLibre } from "maplibre-gl";
import type { StreamChannel as Channel, DataRequest } from "../api/bindings";
import { RouteLayer, createMap, mapStyle } from "../map/maplibre";
import type { ChartType, DataResult } from "./types";
import { message, nearestIndex, pick } from "./util";

type MapConfig = { colour_by: Channel | "none" };

export const routeMap: ChartType<MapConfig> = {
  id: "route-map",
  name: "Route map",
  scope: "activity",
  configSchema: {
    type: "object",
    properties: {
      colour_by: { type: "string", title: "Colour by", enum: ["none", "speed", "hr", "power", "grade", "alt"] },
    },
  },
  defaultConfig: { colour_by: "speed" },
  requests(c, ctx) {
    if (!ctx.activity) return [];
    const channels: Channel[] = ["distance"];
    if (c.colour_by !== "none") channels.push(c.colour_by);
    const reqs: DataRequest[] = [
      { kind: "route", activity: ctx.activity.id, tolerance_m: 3 },
      // Full resolution, to colour and link every route point.
      { kind: "streams", activity: ctx.activity.id, channels, max_points: 1_000_000 },
    ];
    return reqs;
  },
  mount(el, data, config, ctx) {
    let current = data;
    let cfg = config;
    let map: MapLibre | null = null;
    let layer: RouteLayer | null = null;
    let destroyed = false;
    const unsubs: (() => void)[] = [];

    function routeOf(d: DataResult[]) {
      const route = pick(d, "route")?.route;
      const series = new Map((pick(d, "streams")?.series ?? []).map((s) => [s.channel, s.y]));
      return { route, series };
    }

    /** The x value (seconds or metres) of route point `i`. */
    function xOf(i: number): number | null {
      const { route, series } = routeOf(current);
      if (!route) return null;
      const sample = route.index[i];
      if (ctx.xAxis === "distance") {
        const d = series.get("distance")?.[sample];
        return d !== undefined && Number.isFinite(d) ? d : null;
      }
      return sample;
    }

    /** The route point nearest an x value. */
    function pointAt(x: number): number | null {
      const { route, series } = routeOf(current);
      if (!route || route.index.length === 0) return null;
      if (ctx.xAxis === "time") return nearestIndex(route.index, x);
      const dist = series.get("distance");
      if (!dist) return null;
      const along = route.index.map((s) => dist[s]);
      return nearestIndex(along, x);
    }

    function draw(fit: boolean) {
      const { route, series } = routeOf(current);
      if (!route || route.coordinates.length < 2) {
        message(el, "This activity has no GPS track.");
        map?.remove();
        map = null;
        return;
      }
      const values = cfg.colour_by === "none" ? null : route.index.map((s) => series.get(cfg.colour_by as Channel)?.[s] ?? null);
      layer?.show(route.coordinates, values, fit);
    }

    mapStyle().then((style) => {
      if (destroyed) return;
      el.innerHTML = "";
      const container = document.createElement("div");
      container.style.cssText = "position:absolute;inset:0";
      el.appendChild(container);
      map = createMap(container, style);
      layer = new RouteLayer(map);
      draw(true);
      map.on("mousemove", "route", (e) => {
        const { route } = routeOf(current);
        if (!route) return;
        const [lng, lat] = [e.lngLat.lng, e.lngLat.lat];
        let best = 0;
        let bestD = Infinity;
        route.coordinates.forEach(([x, y], i) => {
          const d = (x - lng) ** 2 + (y - lat) ** 2;
          if (d < bestD) {
            bestD = d;
            best = i;
          }
        });
        ctx.setHover(xOf(best));
      });
      map.on("mouseleave", "route", () => ctx.setHover(null));
      unsubs.push(
        ctx.hover.subscribe((x) => {
          const { route } = routeOf(current);
          const i = x === null ? null : pointAt(x);
          layer?.hover(route && i !== null ? route.coordinates[i] : null);
        }),
        ctx.selection.subscribe((sel) => {
          const { route } = routeOf(current);
          if (!route) return;
          if (!sel) return layer?.select([]);
          const [a, b] = [pointAt(sel[0]), pointAt(sel[1])];
          layer?.select(a !== null && b !== null ? route.coordinates.slice(a, b + 1) : []);
        }),
      );
    });

    return {
      update(d, c) {
        const sameRoute = pick(d, "route")?.route.coordinates.length === pick(current, "route")?.route.coordinates.length;
        current = d;
        cfg = c;
        draw(!sameRoute);
      },
      resize() {
        map?.resize();
      },
      destroy() {
        destroyed = true;
        unsubs.forEach((u) => u());
        map?.remove();
        el.innerHTML = "";
      },
    };
  },
};
