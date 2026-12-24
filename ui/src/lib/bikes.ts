// Bikes and the bike maintenance link, as pure functions: which bikes an
// activity can be given, what a rule claims, and how the link's two
// directions stand. `bikes.svelte.ts` holds the bikes the app shows.

import type { Bike, BikeRule, Direction } from "../api/bindings";
import { subSportLabel } from "./format";

/** Whether a bike was ridden at `iso`: bought by then and not yet retired. */
export function bikeActiveAt(bike: Pick<Bike, "purchased_at" | "retired_at">, iso: string): boolean {
  const at = Date.parse(iso);
  return (!bike.purchased_at || at >= Date.parse(bike.purchased_at)) && (!bike.retired_at || at < Date.parse(bike.retired_at));
}

/** The bikes an activity at `iso` can be given, and its current one whatever its dates. */
export function bikesFor(bikes: readonly Bike[], iso: string, current?: number | null): Bike[] {
  return bikes.filter((b) => b.id === current || bikeActiveAt(b, iso));
}

/** `device Edge 840` or `sub-sport Indoor cycling`. */
export function ruleLabel(rule: Pick<BikeRule, "kind" | "value">): string {
  return rule.kind === "device" ? `device ${rule.value}` : `sub-sport ${subSportLabel(rule.value)}`;
}

/** Whether a rule still claims activities after `now`. */
export function ruleCurrent(rule: Pick<BikeRule, "valid_until">, now: Date = new Date()): boolean {
  return rule.valid_until === null || Date.parse(rule.valid_until) > now.getTime();
}

/** A local date for a date input, from an instant; empty for none. */
export function dateInput(iso: string | null | undefined): string {
  if (!iso) return "";
  const d = new Date(iso);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** The instant a date input's local day starts; null for none. */
export function fromDateInput(value: string): string | null {
  return value ? new Date(`${value}T00:00`).toISOString() : null;
}

export const APP_NAMES: Record<string, string> = { harrier: "Harrier", bikemaintenance: "Bike maintenance" };

/** `at once`, `every 45 min`, `every 2 h`, `every 1 h 30 min`. */
export function batchLabel(minutes: number | null): string {
  if (!minutes) return "at once";
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (!hours) return `every ${rest} min`;
  return rest ? `every ${hours} h ${rest} min` : `every ${hours} h`;
}

/** `Harrier → Bike maintenance`. */
export function directionLabel(d: Direction): string {
  return `${APP_NAMES[d.from] ?? d.from} → ${APP_NAMES[d.to] ?? d.to}`;
}

/** Whether changes flow, and when, or which setting stops them. */
export function directionStatus(d: Direction): string {
  if (d.flows) return `Flowing, ${batchLabel(d.batch_minutes)}${d.asks ? `; ${APP_NAMES[d.to] ?? d.to} asks first` : ""}`;
  const reasons = d.stopped_by.map((r) => r.replace(/^(harrier|bikemaintenance)\b/, (app) => APP_NAMES[app]));
  return `Stopped: ${reasons.join("; ")}`;
}

/** How the receiver takes changes: `Automatically`, `Asks first`, or `Off`. */
export function takesLabel(d: Pick<Direction, "receives" | "asks">): string {
  if (d.receives === null) return "—";
  if (!d.receives) return "Off";
  return d.asks ? "Asks first" : "Automatically";
}

/** The take setting as one choice. */
export type TakeMode = "auto" | "ask" | "off";

export function takeMode(settings: { receive: boolean; review?: boolean }): TakeMode {
  return !settings.receive ? "off" : settings.review ? "ask" : "auto";
}

export function withTakeMode<T extends { receive: boolean; review?: boolean }>(settings: T, mode: TakeMode): T {
  return { ...settings, receive: mode !== "off", review: mode === "ask" };
}

/** A setting's state, `—` when the other app has not reported it. */
export function onOff(value: boolean | null): string {
  return value === null ? "—" : value ? "On" : "Off";
}
