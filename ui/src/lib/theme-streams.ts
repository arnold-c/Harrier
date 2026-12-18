// The current colour theme's stream colours, used by every plot, curve and
// chart script. Kept apart from `appearance.ts`, which the chart helpers
// depend on through the app state.

import { derived } from "svelte/store";
import { setStreamColours } from "../charts/util";
import { currentTheme } from "./appearance";
import { bumpPalette } from "./palette";
import { themeStreams } from "./themes";

/** The current theme's stream colours as JSON, so they compare by value. */
const streamsJson = derived(currentTheme, (t) => JSON.stringify(themeStreams(t)));

/**
 * Colours streams with the current theme's colours from now on, redrawing
 * charts only when those change (not when other theme colours do).
 * Returns a function that stops following.
 */
export function followThemeStreams(): () => void {
  let first = true;
  return streamsJson.subscribe((json) => {
    setStreamColours(JSON.parse(json));
    if (!first) bumpPalette();
    first = false;
  });
}
