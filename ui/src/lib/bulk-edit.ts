// Editing several activities at once: the fields chosen in the dialog, and
// the patch each activity gets from them. Keywords can be added to or
// removed from each activity's own, or replace them.

import type { Activity, ActivityPatch } from "../api/bindings";
import { sportPatch } from "./sports";
import type { SportDef } from "./sports";

export type KeywordMode = "add" | "remove" | "replace";

/** The fields to change; those left out stay as each activity has them. `null` clears a field. */
export type BulkEdit = {
  /** A sport's key, built-in or the user's own. */
  sport?: string;
  sub_sport?: string | null;
  workout_code?: string | null;
  workout_zone?: number | null;
  rpe?: number | null;
  weight_kg?: number | null;
  keywords?: { mode: KeywordMode; words: string[] };
};

/** Keywords typed with commas between them: "hills, race" → ["hills", "race"]. */
export function parseKeywords(text: string): string[] {
  return text
    .split(",")
    .map((k) => k.trim())
    .filter(Boolean);
}

/** An activity's keywords changed as `mode` says, matching words regardless of case. */
export function editKeywords(own: readonly string[], mode: KeywordMode, words: readonly string[]): string[] {
  const lower = (k: string) => k.toLowerCase();
  if (mode === "replace") return [...words];
  if (mode === "remove") return own.filter((k) => !words.some((w) => lower(w) === lower(k)));
  return [...own, ...words.filter((w, i) => !own.some((k) => lower(k) === lower(w)) && words.findIndex((x) => lower(x) === lower(w)) === i)];
}

/** The patch that applies `edit` to `a`, or null when it changes nothing there. */
export function bulkPatch(a: Activity, edit: BulkEdit, defs: readonly SportDef[]): ActivityPatch | null {
  const patch: ActivityPatch = {};
  if (edit.sport !== undefined) {
    const sport = sportPatch(edit.sport, defs, a.sub_sport);
    if (sport) Object.assign(patch, sport);
  }
  if (edit.sub_sport !== undefined) patch.sub_sport = edit.sub_sport;
  if (edit.workout_code !== undefined) patch.workout_code = edit.workout_code;
  if (edit.workout_zone !== undefined) patch.workout_zone = edit.workout_zone;
  if (edit.rpe !== undefined) patch.rpe = edit.rpe;
  if (edit.weight_kg !== undefined) patch.weight_kg = edit.weight_kg;
  if (edit.keywords) patch.keywords = editKeywords(a.keywords ?? [], edit.keywords.mode, edit.keywords.words);
  return unchanged(a, patch) ? null : patch;
}

/** Whether every field of `patch` already holds on `a`. */
function unchanged(a: Activity, patch: ActivityPatch): boolean {
  return Object.entries(patch).every(([k, v]) => {
    const own = (a as unknown as Record<string, unknown>)[k] ?? null;
    return Array.isArray(v) ? JSON.stringify(v) === JSON.stringify(own ?? []) : v === own;
  });
}
