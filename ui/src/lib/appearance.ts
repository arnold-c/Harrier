// The colour theme the app shows. Appearance preferences and user themes are
// saved in the library's settings as `ui_appearance` and `ui_themes`, and
// copied to localStorage so the right colours show before those load.

import { derived, get, writable } from "svelte/store";
import type { Readable } from "svelte/store";
import { api, inTauri } from "../api/client";
import type { Value } from "../api/client";
import { DEFAULT_APPEARANCE, activeTheme, parseAppearance, parseThemes, themeDeclarations } from "./themes";
import type { Appearance, ColourTheme } from "./themes";

const CACHE_KEY = "harrier.appearance.v1";

type Saved = { appearance: Appearance; themes: ColourTheme[] };

function readCache(): Saved {
  try {
    const raw = JSON.parse(localStorage.getItem(CACHE_KEY) ?? "null");
    return { appearance: parseAppearance(raw?.appearance), themes: parseThemes(raw?.themes) };
  } catch {
    return { appearance: DEFAULT_APPEARANCE, themes: [] };
  }
}

function writeCache(saved: Saved): void {
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(saved));
  } catch {
    // Ignore storage errors: the settings still hold them.
  }
}

const DARK_QUERY = "(prefers-color-scheme: dark)";

function systemIsDark(): boolean {
  return typeof window !== "undefined" && !!window.matchMedia?.(DARK_QUERY).matches;
}

const cached = typeof localStorage === "undefined" ? { appearance: DEFAULT_APPEARANCE, themes: [] } : readCache();

export const appearance = writable<Appearance>(cached.appearance);
export const userThemes = writable<ColourTheme[]>(cached.themes);
const systemDark = writable(systemIsDark());

/** The theme showing now. */
export const currentTheme: Readable<ColourTheme> = derived([appearance, userThemes, systemDark], ([a, user, dark]) => activeTheme(a, user, dark));

function apply(theme: ColourTheme): void {
  const root = document.documentElement.style;
  for (const [name, value] of themeDeclarations(theme)) root.setProperty(name, value);
}

/** Shows the current theme from now on, following the system's dark mode. Call once, before mounting. */
export function startAppearance(): void {
  currentTheme.subscribe(apply);
  window.matchMedia?.(DARK_QUERY).addEventListener("change", (e) => systemDark.set(e.matches));
}

/** Loads the saved preferences and themes. */
export async function restoreAppearance(): Promise<void> {
  const [a, t] = await Promise.all([api.settingsGet("ui_appearance"), api.settingsGet("ui_themes")]);
  if (a !== null && a !== undefined) appearance.set(parseAppearance(a));
  if (t !== null && t !== undefined) userThemes.set(parseThemes(t));
  writeCache({ appearance: get(appearance), themes: get(userThemes) });
}

export async function setAppearance(next: Appearance): Promise<void> {
  appearance.set(next);
  writeCache({ appearance: next, themes: get(userThemes) });
  if (inTauri()) await api.settingsSet("ui_appearance", next as unknown as Value);
}

function withTheme(list: ColourTheme[], theme: ColourTheme): ColourTheme[] {
  return list.some((t) => t.id === theme.id) ? list.map((t) => (t.id === theme.id ? theme : t)) : [...list, theme];
}

/** Shows a change to a user theme without saving it, e.g. while a colour picker moves. */
export function previewTheme(theme: ColourTheme): void {
  userThemes.update((list) => withTheme(list, theme));
}

/** Adds `theme`, or replaces the user theme with its id. */
export async function saveTheme(theme: ColourTheme): Promise<void> {
  await saveThemes(withTheme(get(userThemes), theme));
}

/** Deletes a user theme; appearance falls back to the built-in theme of its scheme. */
export async function deleteTheme(id: string): Promise<void> {
  await saveThemes(get(userThemes).filter((t) => t.id !== id));
  const a = get(appearance);
  if (a.light === id || a.dark === id) {
    await setAppearance({ ...a, light: a.light === id ? DEFAULT_APPEARANCE.light : a.light, dark: a.dark === id ? DEFAULT_APPEARANCE.dark : a.dark });
  }
}

async function saveThemes(next: ColourTheme[]): Promise<void> {
  userThemes.set(next);
  writeCache({ appearance: get(appearance), themes: next });
  if (inTauri()) await api.settingsSet("ui_themes", next as unknown as Value);
}
