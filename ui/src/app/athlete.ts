// The athlete's dialogs, which the Athlete menu opens from anywhere as well
// as the Athlete tab.

import { writable } from "svelte/store";

/** The athlete settings dialog: profile details and zone priorities. */
export const athleteSettingsOpen = writable(false);

/** The body-metric CSV import. */
export const bodyImportOpen = writable(false);
