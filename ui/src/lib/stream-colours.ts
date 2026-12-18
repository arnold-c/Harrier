// The user's colours of data streams (channels such as heart rate, and
// fields read from files), saved as the `stream_colours` setting. Plot
// tiles can colour their streams otherwise in their own settings.

import { writable } from "svelte/store";
import { api, inTauri } from "../api/client";
import type { Value } from "../api/client";
import { setStreamColours } from "../charts/util";
import { bumpPalette } from "./palette";

/** Colours the user chose, by stream key; streams left out keep their defaults. */
export const streamColours = writable<Record<string, string>>({});

const isHex = (v: unknown): v is string => typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v);

/** The setting as stored, keeping only colours. */
export function parseStreamColours(raw: unknown): Record<string, string> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  return Object.fromEntries(Object.entries(raw).filter(([k, v]) => k.trim() !== "" && isHex(v)));
}

/** `colours` with `key` set to `colour`, or with null back to its default. */
export function withStreamColour(colours: Record<string, string>, key: string, colour: string | null): Record<string, string> {
  const next = { ...colours };
  if (colour === null) delete next[key];
  else next[key] = colour;
  return next;
}

/** Shows `colours` without saving them, e.g. while a colour picker moves. */
export function previewStreamColours(colours: Record<string, string>): void {
  streamColours.set(colours);
  setStreamColours(colours);
  bumpPalette();
}

export async function saveStreamColours(colours: Record<string, string>): Promise<void> {
  previewStreamColours(colours);
  if (inTauri()) await api.settingsSet("stream_colours", colours as unknown as Value);
}

export async function restoreStreamColours(): Promise<void> {
  previewStreamColours(parseStreamColours(await api.settingsGet("stream_colours")));
}
