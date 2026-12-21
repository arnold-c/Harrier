// Choosing streams in settings: the options an activity offers, and editing
// the panels of an activity plot, lists of stream keys (channels or fields
// read from the file), one list per panel. Every panel function returns
// new panels and leaves its input alone.

import type { FieldInfo, StreamChannel as Channel, StreamKey } from "../api/bindings";
import type { ChartContext } from "../charts/types";
import { CHANNELS, PACE_KEYS, PLOT_CHANNELS, paceSpeed, streamDisplay, streamLabel } from "../charts/util";

/** A stream a setting can name; `unit` is a field's unit from the file. */
export type StreamOption = { key: StreamKey; field: boolean; unit: string | null };

/**
 * The plottable channels, in the usual order, then the fields. With `all`,
 * the other channels too (distance, position, ...), after the plottable
 * ones.
 */
export function streamOptions(channels: readonly Channel[], fields: readonly FieldInfo[], all = false): StreamOption[] {
  const order = all ? [...PLOT_CHANNELS, ...CHANNELS.filter((c) => !PLOT_CHANNELS.includes(c))] : PLOT_CHANNELS;
  return [
    ...order.filter((c) => channels.includes(c)).map((key) => ({ key, field: false, unit: null })),
    ...fields.map((f) => ({ key: f.key, field: true, unit: f.unit })),
  ];
}

/** Options with each speed channel followed by its pace, which activity plots work out themselves. */
export function withPaceOptions(options: readonly StreamOption[]): StreamOption[] {
  return options.flatMap((o) => [
    o,
    ...(o.field ? [] : PACE_KEYS.filter((k) => paceSpeed(k) === o.key).map((key) => ({ key, field: false, unit: null }))),
  ]);
}

/** The streams of the context's activity, or null without one. */
export async function loadStreamOptions(ctx: ChartContext | undefined, all = false): Promise<StreamOption[] | null> {
  if (!ctx?.activity) return null;
  const [info] = await ctx.fetch([{ kind: "stream-info", activity: ctx.activity.id }]);
  return info?.kind === "stream-info" ? streamOptions(info.channels, info.fields, all) : null;
}

/** "Heart rate", or a field with its unit: "Stance time (ms)". */
export function optionLabel(o: StreamOption): string {
  const unit = o.field ? streamDisplay(o.key, "metric", false, o.unit).unit : "";
  return unit ? `${streamLabel(o.key)} (${unit})` : streamLabel(o.key);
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
