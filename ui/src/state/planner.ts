// Whether the adaptive planner is on and which planner the Plan tab opens
// on, kept in the library's settings and loaded at start-up.

import { writable, type Writable } from "svelte/store";
import { api, inTauri } from "../api/client";
import { DEFAULT_PLANNER_PREFS, parsePlannerPrefs, type PlannerPrefs } from "../lib/plan-calendar";

const ADAPTIVE = "adaptive_planner";
const DEFAULT_PAGE = "plan_default_page";

export const plannerPrefs: Writable<PlannerPrefs> = writable(DEFAULT_PLANNER_PREFS);

export async function loadPlannerPrefs(): Promise<void> {
  if (!inTauri()) return;
  const [adaptive, page] = await Promise.all([api.settingsGet(ADAPTIVE), api.settingsGet(DEFAULT_PAGE)]);
  plannerPrefs.set(parsePlannerPrefs(adaptive, page));
}

export async function savePlannerPrefs(next: PlannerPrefs): Promise<void> {
  plannerPrefs.set(next);
  if (!inTauri()) return;
  await Promise.all([api.settingsSet(ADAPTIVE, next.adaptive), api.settingsSet(DEFAULT_PAGE, next.defaultPage)]);
}
