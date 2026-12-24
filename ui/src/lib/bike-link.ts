// The bike maintenance link, as pure functions: how its two directions
// stand and how each app takes changes.

import type { Direction } from "../api/bindings";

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
