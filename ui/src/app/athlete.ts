// The athlete's dialogs, and what the Athlete tab should show, which the
// Athlete menu opens from anywhere as well as the tab; and saving the
// athlete's details, which Settings' Profile and Zones edit.

import { writable } from "svelte/store";
import { api } from "../api/client";
import type { Athlete, Sport, ZoneKind } from "../api/bindings";
import type { ThresholdProposal } from "../lib/thresholds";
import { bumpData, tab } from "../state/context";
import { closeSettings } from "./settings";

/**
 * Saves `change` to the open athlete's details, onto them as saved now,
 * so sections editing different details leave each other's alone.
 */
export async function saveAthlete(change: Partial<Athlete>): Promise<Athlete> {
  const saved = { ...(await api.athleteGet()), ...change };
  await api.athleteUpdate(saved);
  bumpData();
  return saved;
}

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
