// Equipment as pure functions: which items an activity can be given and
// what a rule claims. `equipment.svelte.ts` holds the equipment the app
// shows.

import type { Equipment, EquipmentRule } from "../api/bindings";
import { subSportLabel } from "./format";

/** Whether an item was in use at `iso`: bought by then and not yet retired. */
export function activeAt(item: Pick<Equipment, "purchased_at" | "retired_at">, iso: string): boolean {
  const at = Date.parse(iso);
  return (!item.purchased_at || at >= Date.parse(item.purchased_at)) && (!item.retired_at || at < Date.parse(item.retired_at));
}

/** The items an activity at `iso` can be given, and its current one whatever its dates. */
export function equipmentFor(items: readonly Equipment[], iso: string, current?: number | null): Equipment[] {
  return items.filter((e) => e.id === current || activeAt(e, iso));
}

/** `device Edge 840` or `sub-sport Indoor cycling`. */
export function ruleLabel(rule: Pick<EquipmentRule, "kind" | "value">): string {
  return rule.kind === "device" ? `device ${rule.value}` : `sub-sport ${subSportLabel(rule.value)}`;
}

/** Whether a rule still claims activities after `now`. */
export function ruleCurrent(rule: Pick<EquipmentRule, "valid_until">, now: Date = new Date()): boolean {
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
