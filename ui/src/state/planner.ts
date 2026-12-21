// Whether the adaptive planner is on, which planner the Plan tab opens
// on, and whether a banner shows the next workout on the calendar, kept
// in the library's settings and loaded at start-up.

import { writable, type Writable } from "svelte/store";
import { api, inTauri } from "../api/client";
import { DEFAULT_PLANNER_PREFS, parsePlannerPrefs, type PlannerPrefs } from "../lib/plan-calendar";

const ADAPTIVE = "adaptive_planner";
const DEFAULT_PAGE = "plan_default_page";
const NEXT_WORKOUT_BANNER = "next_workout_banner";

export const plannerPrefs: Writable<PlannerPrefs> = writable(DEFAULT_PLANNER_PREFS);

/** Show today's (or tomorrow's) workout above the Calendar and Activities tabs. Off by default. */
export const nextWorkoutBanner: Writable<boolean> = writable(false);

export async function loadPlannerPrefs(): Promise<void> {
  if (!inTauri()) return;
  const [adaptive, page, banner] = await Promise.all([
    api.settingsGet(ADAPTIVE),
    api.settingsGet(DEFAULT_PAGE),
    api.settingsGet(NEXT_WORKOUT_BANNER),
  ]);
  plannerPrefs.set(parsePlannerPrefs(adaptive, page));
  nextWorkoutBanner.set(banner === true);
}

export async function savePlannerPrefs(next: PlannerPrefs): Promise<void> {
  plannerPrefs.set(next);
  if (!inTauri()) return;
  await Promise.all([api.settingsSet(ADAPTIVE, next.adaptive), api.settingsSet(DEFAULT_PAGE, next.defaultPage)]);
}

export async function saveNextWorkoutBanner(on: boolean): Promise<void> {
  nextWorkoutBanner.set(on);
  if (inTauri()) await api.settingsSet(NEXT_WORKOUT_BANNER, on);
}
