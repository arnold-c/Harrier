// The athlete's dialogs, and what the Athlete tab should show, which the
// Athlete menu opens from anywhere as well as the tab.

import { writable } from "svelte/store";
import type { Sport, ZoneKind } from "../api/bindings";
import type { ThresholdProposal } from "../lib/thresholds";
import { tab } from "../state/context";
import { closeSettings } from "./settings";

/** The athlete settings dialog: profile details and zone priorities. */
export const athleteSettingsOpen = writable(false);

/** The body-metric CSV import. */
export const bodyImportOpen = writable(false);

/** Thresholds measured on an activity, waiting to be saved or dismissed. */
export const thresholdProposal = writable<ThresholdProposal | null>(null);

/** A part of the Athlete tab to bring forward: the thresholds, or the zones of a sport and kind to edit. */
export type AthleteFocus = { section: "thresholds" } | { section: "zones"; sport: Sport | null; kind: ZoneKind };

/** Set until the Athlete tab has shown it. */
export const athleteFocus = writable<AthleteFocus | null>(null);

export function showOnAthleteTab(focus: AthleteFocus): void {
  closeSettings();
  athleteFocus.set(focus);
  tab.set("athlete");
}
