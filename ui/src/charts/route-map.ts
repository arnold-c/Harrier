// The route map: the route coloured by a channel, linked to the plots
// through the shared hover, selection and zoom, with a panel of intervals
// and segments (see map/RouteMapView.svelte).

import { mount, unmount } from "svelte";
import { writable } from "svelte/store";
import type { StreamChannel as Channel, DataRequest } from "../api/bindings";
import RouteMapView from "../map/RouteMapView.svelte";
import type { MapConfig } from "../map/RouteMapView.svelte";
import type { ChartType, DataResult } from "./types";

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
      { kind: "laps", activity: ctx.activity.id },
      { kind: "activity-efforts", activity: ctx.activity.id },
    ];
    return reqs;
  },
  mount(el, data, config, ctx) {
    const input = writable<{ data: DataResult[]; config: MapConfig }>({ data, config });
    el.innerHTML = "";
    const view = mount(RouteMapView, { target: el, props: { input, ctx } });
    return {
      update(d, c) {
        input.set({ data: d, config: c });
      },
      resize() {
        view.resize();
      },
      destroy() {
        unmount(view);
        el.innerHTML = "";
      },
    };
  },
};
