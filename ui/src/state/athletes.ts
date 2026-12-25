// The library's athletes and the one this window has open. Everything the
// window shows is the open athlete's, so switching reloads the window,
// which then opens the athlete chosen; the choice is kept for the window
// (sessionStorage), so a reload stays on it, while a new window opens the
// athlete used most recently.

import { get, writable } from "svelte/store";
import { api, errorMessage, hasMenuBar, inTauri } from "../api/client";
import type { AthleteName } from "../api/client";
import { setAthleteId, setAthleteNames } from "../api/athlete";
import { askText, notify } from "../lib/ask";

/** Where the window keeps the athlete it has open across reloads. */
export const WINDOW_ATHLETE_KEY = "harrier-athlete";

export const athletes = writable<AthleteName[]>([]);
export const currentAthlete = writable<AthleteName | null>(null);

/** The athlete kept for this window, if one is. */
export function keptAthlete(storage: Pick<Storage, "getItem"> = sessionStorage): number | null {
  const id = Number(storage.getItem(WINDOW_ATHLETE_KEY));
  return Number.isInteger(id) && id > 0 ? id : null;
}

function adopt(a: AthleteName): void {
  setAthleteId(a.id);
  sessionStorage.setItem(WINDOW_ATHLETE_KEY, String(a.id));
  currentAthlete.set(a);
}

/**
 * Opens the athlete kept for this window, else the library's most recent
 * (also when the kept one has been removed). Runs before the app mounts,
 * so every command it sends carries the athlete.
 */
export async function openAthleteAtStart(): Promise<void> {
  if (!inTauri()) return;
  setAthleteId(keptAthlete());
  let opened: AthleteName;
  try {
    opened = await api.athletesOpen();
  } catch {
    setAthleteId(null);
    opened = await api.athletesOpen();
  }
  adopt(opened);
  await refreshAthletes();
}

/** Lists the athletes again, and gives the menu bar them. */
export async function refreshAthletes(): Promise<void> {
  const list = await api.athletesList();
  athletes.set(list);
  setAthleteNames(list);
  const current = get(currentAthlete);
  const named = list.find((a) => a.id === current?.id);
  if (named) currentAthlete.set(named);
  if (hasMenuBar()) {
    await api.setMenuAthletes(list, current?.id ?? null).catch(() => {});
  }
}

/** Switches the window to athlete `id`. */
export function switchAthlete(id: number): void {
  if (id === get(currentAthlete)?.id) return;
  sessionStorage.setItem(WINDOW_ATHLETE_KEY, String(id));
  location.reload();
}

/** Adds an athlete and switches to them, calling `beforeSwitch` once they are added. */
export async function createAthlete(name: string, beforeSwitch: () => void = () => {}): Promise<void> {
  const a = await api.athletesCreate(name);
  beforeSwitch();
  switchAthlete(a.id);
}

/** Asks for a new athlete's name, then adds them and switches to them. */
export async function newAthleteDialog(beforeSwitch?: () => void): Promise<void> {
  const name = await askText("New athlete's name");
  if (!name?.trim()) return;
  await createAthlete(name, beforeSwitch).catch((e) => notify(errorMessage(e)));
}

/**
 * Catches every athlete up (re-reading files older readers read, stale
 * metrics), not just the open one, which is done when it is opened.
 */
export async function recomputeEveryAthlete(): Promise<void> {
  await api
    .recomputeEveryAthlete()
    .then((n) => notify(`Recomputing metrics for ${n} ${n === 1 ? "athlete" : "athletes"} in the background.`))
    .catch((e) => notify(errorMessage(e)));
}

export async function renameAthlete(id: number, name: string): Promise<void> {
  await api.athletesRename(id, name);
  await refreshAthletes();
}

/** Removes an athlete; removing the open one opens the most recent other. */
export async function deleteAthlete(id: number): Promise<void> {
  await api.athletesDelete(id);
  if (id === get(currentAthlete)?.id) {
    sessionStorage.removeItem(WINDOW_ATHLETE_KEY);
    location.reload();
  } else {
    await refreshAthletes();
  }
}

/** The menu bar's id for switching to an athlete. */
export const ATHLETE_MENU_PREFIX = "athlete-open:";

/** The athlete a menu item switches to, if it is one of those. */
export function athleteOfMenuItem(action: string): number | null {
  if (!action.startsWith(ATHLETE_MENU_PREFIX)) return null;
  const id = Number(action.slice(ATHLETE_MENU_PREFIX.length));
  return Number.isInteger(id) ? id : null;
}
