// Equipment as pure functions: the slots an activity has (one item per
// category), which items each can take, and what a rule claims.
// `equipment.svelte.ts` holds the equipment the app shows.

import type { Activity, Equipment, EquipmentRule, Sport } from "../api/bindings";
import type { ActivityQueryContext } from "./activity-query";
import { subSportLabel } from "./format";

/** The category of bikes, which the bike maintenance link keeps in step. */
export const BIKE_CATEGORY = "bike";

/** `Bike`, `Ski boots`. */
export function categoryLabel(category: string): string {
  return category ? category[0].toUpperCase() + category.slice(1) : category;
}

/** Orders categories or sports: bikes first, then alphabetically. */
export function bikeFirst(a: string, b: string): number {
  if (a === b) return 0;
  if (a === BIKE_CATEGORY) return -1;
  if (b === BIKE_CATEGORY) return 1;
  return a.localeCompare(b);
}

/** Whether an item was in use at `iso`: bought by then and not yet retired. */
export function activeAt(item: Pick<Equipment, "purchased_at" | "retired_at">, iso: string): boolean {
  const at = Date.parse(iso);
  return (!item.purchased_at || at >= Date.parse(item.purchased_at)) && (!item.retired_at || at < Date.parse(item.retired_at));
}

/** The item of `category` among `held` (an activity's equipment), if any. */
export function heldIn(items: readonly Equipment[], held: readonly number[] | undefined, category: string): Equipment | undefined {
  return items.find((e) => e.category === category && (held ?? []).includes(e.id));
}

/** The names of an activity's equipment, bikes first. */
export function heldNames(items: readonly Equipment[], held: readonly number[] | undefined): string[] {
  return items
    .filter((e) => (held ?? []).includes(e.id))
    .sort((a, b) => bikeFirst(a.category, b.category))
    .map((e) => e.name);
}

/** One of an activity's slots: its item, and the items it can take. */
export interface Slot {
  category: string;
  current: Equipment | null;
  options: Equipment[];
}

type Holder = Pick<Activity, "sport" | "start_utc" | "equipment_ids">;

/**
 * An activity's slots: a category of each item for its sport, and of each
 * item it holds, bikes first. Each slot offers the items of that category
 * for its sport in use that day, and its current item whatever its dates.
 */
export function slotsFor(items: readonly Equipment[], activity: Holder): Slot[] {
  const held = activity.equipment_ids ?? [];
  const ours = (e: Equipment) => e.sport === activity.sport || held.includes(e.id);
  const categories = [...new Set(items.filter(ours).map((e) => e.category))].sort(bikeFirst);
  return categories.map((category) => {
    const current = heldIn(items, held, category) ?? null;
    const options = items.filter(
      (e) => e.category === category && (e.id === current?.id || (e.sport === activity.sport && activeAt(e, activity.start_utc))),
    );
    return { category, current, options };
  });
}

/** Categories to suggest for a sport's equipment, before those in use. */
const CATEGORY_SUGGESTIONS: Record<Sport, string[]> = {
  bike: ["bike", "shoes", "helmet", "power meter", "trainer"],
  run: ["shoes", "insoles"],
  swim: ["wetsuit", "goggles"],
  walk: ["shoes", "boots", "poles"],
  hike: ["boots", "poles", "pack"],
  row: ["boat", "erg", "oars"],
  ski: ["skis", "boots", "poles", "bindings"],
  strength: ["shoes", "belt"],
  other: [],
};

/** The categories to offer for a sport's equipment: those in use, then the usual ones. */
export function categorySuggestions(items: readonly Equipment[], sport: Sport): string[] {
  return [...new Set([...categoriesOf(items, sport), ...CATEGORY_SUGGESTIONS[sport]])];
}

/** The categories of a sport's equipment, bikes first. */
export function categoriesOf(items: readonly Equipment[], sport: Sport): string[] {
  return [...new Set(items.filter((e) => e.sport === sport).map((e) => e.category))].sort(bikeFirst);
}

/** The equipment filter's choices for one sport: each category to be missing, and each item. */
export interface EquipmentChoices {
  sport: Sport;
  categories: string[];
  items: Equipment[];
}

/** The equipment filter's choices, by sport with bikes first. */
export function equipmentChoices(items: readonly Equipment[]): EquipmentChoices[] {
  const own = items.filter((e) => !e.review);
  return [...new Set(own.map((e) => e.sport))].sort(bikeFirst).map((sport) => {
    const ofSport = own.filter((e) => e.sport === sport);
    return { sport, categories: categoriesOf(ofSport, sport), items: ofSport };
  });
}

/** An equipment filter value: an item used, a category missing on a sport's activities, or equipment of another sport. */
export const itemFilter = (item: Pick<Equipment, "id">) => `item:${item.id}`;
export const missingFilter = (sport: Sport, category: string) => `missing:${sport}:${category}`;
export const OTHER_SPORT_FILTER = "other-sport";

/** The expression and test of an equipment filter value; null for none or an unknown item. */
export function equipmentFilter(
  value: string,
  items: readonly Equipment[],
): { expr: string; test: (ctx: ActivityQueryContext) => boolean } | null {
  const [kind, ...rest] = value.split(":");
  if (kind === "item") {
    const item = items.find((e) => String(e.id) === rest[0]);
    if (!item) return null;
    return {
      expr: `equipment(${JSON.stringify(item.name)})`,
      test: (ctx) => (ctx.activity.equipment_ids ?? []).includes(item.id),
    };
  }
  if (kind === "missing" && rest.length === 2) {
    const [sport, category] = rest;
    return {
      expr: `(sport == ${JSON.stringify(sport)} && !equipment_categories.includes(${JSON.stringify(category)}))`,
      test: (ctx) => ctx.activity.sport === sport && !ctx.equipment.some((e) => e.category === category),
    };
  }
  if (kind === OTHER_SPORT_FILTER) {
    return {
      expr: "equipment_sports.some(s => s != sport)",
      test: (ctx) => ctx.equipment.some((e) => e.sport !== ctx.activity.sport),
    };
  }
  return null;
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
