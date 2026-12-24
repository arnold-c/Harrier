// The Settings dialog: whether it is open, and on which tab.

import { writable } from "svelte/store";

export const SETTINGS_TABS = [
  { id: "general", label: "General" },
  { id: "appearance", label: "Appearance" },
  { id: "sports", label: "Sports" },
  { id: "equipment", label: "Equipment" },
  { id: "library", label: "Library" },
  { id: "import", label: "Import" },
  { id: "data", label: "Data handling" },
  { id: "maps", label: "Maps" },
  { id: "charts", label: "Pages & charts" },
  { id: "metrics", label: "Metrics" },
  { id: "planner", label: "Planner" },
  { id: "shortcuts", label: "Shortcuts" },
] as const;

export type SettingsTab = (typeof SETTINGS_TABS)[number]["id"];

/** The tab the Settings dialog shows, or null while it is closed. */
export const settingsTab = writable<SettingsTab | null>(null);

export function openSettings(tab: SettingsTab = "general"): void {
  settingsTab.set(tab);
}

export function closeSettings(): void {
  settingsTab.set(null);
}
