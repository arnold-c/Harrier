// The Settings dialog: whether it is open, and on which tab. Tabs come in
// two groups: the library's, shared by every athlete, then the open
// athlete's own. Tab labels are unique across groups, so "Settings →
// Import" names one.

import { writable } from "svelte/store";

export const SETTINGS_GROUPS = [
  { id: "shared", label: "Shared", note: "The same for every athlete" },
  { id: "athlete", label: "Athlete", note: "Only the athlete chosen here" },
] as const;

export type SettingsGroup = (typeof SETTINGS_GROUPS)[number]["id"];

export const SETTINGS_TABS = [
  { id: "general", label: "General", group: "shared" },
  { id: "appearance", label: "Appearance", group: "shared" },
  { id: "sports", label: "Sports", group: "shared" },
  { id: "library", label: "Library", group: "shared" },
  { id: "matching", label: "Import matching", group: "shared" },
  { id: "data", label: "Data handling", group: "shared" },
  { id: "maps", label: "Maps", group: "shared" },
  { id: "charts", label: "Charts", group: "shared" },
  { id: "metrics", label: "Metrics", group: "shared" },
  { id: "plan-tab", label: "Plan tab", group: "shared" },
  { id: "shortcuts", label: "Shortcuts", group: "shared" },
  { id: "profile", label: "Profile", group: "athlete" },
  { id: "zones", label: "Zones", group: "athlete" },
  { id: "import", label: "Import", group: "athlete" },
  { id: "equipment", label: "Equipment", group: "athlete" },
  { id: "pages", label: "Pages", group: "athlete" },
  { id: "planner", label: "Planner", group: "athlete" },
] as const satisfies readonly { id: string; label: string; group: SettingsGroup }[];

export type SettingsTab = (typeof SETTINGS_TABS)[number]["id"];

/** The tab the Settings dialog shows, or null while it is closed. */
export const settingsTab = writable<SettingsTab | null>(null);

export function openSettings(tab: SettingsTab = "general"): void {
  settingsTab.set(tab);
}

export function closeSettings(): void {
  settingsTab.set(null);
}

/** Where the window keeps the tab to reopen Settings on after it reloads, as switching athlete does. */
const REOPEN_KEY = "harrier-reopen-settings";

/** Reopens Settings on `tab` once the window has reloaded. */
export function reopenSettingsAfterReload(tab: SettingsTab, storage: Pick<Storage, "setItem"> = sessionStorage): void {
  storage.setItem(REOPEN_KEY, tab);
}

/** The tab to reopen Settings on, if the window reloaded to show one; it is forgotten once read. */
export function settingsToReopen(storage: Pick<Storage, "getItem" | "removeItem"> = sessionStorage): SettingsTab | null {
  const tab = storage.getItem(REOPEN_KEY);
  storage.removeItem(REOPEN_KEY);
  return SETTINGS_TABS.find((t) => t.id === tab)?.id ?? null;
}
