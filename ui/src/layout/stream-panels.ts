// Editing the panels of an activity plot: lists of stream keys (channels
// or fields read from the file), one list per panel. Every function returns
// new panels and leaves its input alone.

import type { FieldInfo, StreamChannel as Channel, StreamKey } from "../api/bindings";
import { PLOT_CHANNELS } from "../charts/util";

/** A stream a panel can show; `unit` is a field's unit from the file. */
export type StreamOption = { key: StreamKey; field: boolean; unit: string | null };

/** The plottable channels, in the usual order, then the fields. */
export function streamOptions(channels: readonly Channel[], fields: readonly FieldInfo[]): StreamOption[] {
  return [
    ...PLOT_CHANNELS.filter((c) => channels.includes(c)).map((key) => ({ key, field: false, unit: null })),
    ...fields.map((f) => ({ key: f.key, field: true, unit: f.unit })),
  ];
}

/** The plottable channels, for when no activity says what it has. */
export const DEFAULT_OPTIONS: StreamOption[] = streamOptions(PLOT_CHANNELS, []);

export function addToPanel(panels: StreamKey[][], i: number, key: StreamKey): StreamKey[][] {
  return panels.map((g, j) => (j === i && !g.includes(key) ? [...g, key] : g));
}

/** Removes a key from a panel, and the panel once it is empty. */
export function removeFromPanel(panels: StreamKey[][], i: number, key: StreamKey): StreamKey[][] {
  return panels.map((g, j) => (j === i ? g.filter((k) => k !== key) : g)).filter((g) => g.length > 0);
}

export function removePanel(panels: StreamKey[][], i: number): StreamKey[][] {
  return panels.filter((_, j) => j !== i);
}

export function movePanel(panels: StreamKey[][], i: number, by: -1 | 1): StreamKey[][] {
  const j = i + by;
  if (j < 0 || j >= panels.length) return panels;
  const out = [...panels];
  [out[i], out[j]] = [out[j], out[i]];
  return out;
}

/** Options no panel shows yet. */
export function unshown(panels: StreamKey[][], options: StreamOption[]): StreamOption[] {
  const shown = new Set(panels.flat());
  return options.filter((o) => !shown.has(o.key));
}

/** Adds a panel for every option no panel shows yet. */
export function showAll(panels: StreamKey[][], options: StreamOption[]): StreamKey[][] {
  return [...panels, ...unshown(panels, options).map((o) => [o.key])];
}
