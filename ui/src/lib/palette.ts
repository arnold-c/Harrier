// Bumped whenever sport or stream colours change, so charts that drew with
// the old ones redraw (tiles include it in what they watch).

import { writable } from "svelte/store";

export const paletteVersion = writable(0);

export function bumpPalette(): void {
  paletteVersion.update((v) => v + 1);
}
