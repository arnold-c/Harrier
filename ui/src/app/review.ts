// The auto-import review and merges: what waits for review, the merge
// labels given to it in this session, and the full-screen view (review or
// merge) that replaces the tabs while open. Only one activity pane is
// mounted at a time, so the tabs are hidden while a full-screen view shows.

import { derived, get, writable } from "svelte/store";
import { api, inTauri } from "../api/client";
import type { Bounds, MergeField, MergeMode, StagedActivity } from "../api/client";
import type { FieldDiffKind } from "../lib/merge";
import { bumpData } from "../state/context";

export type MergeFieldHighlight = {
  diff: FieldDiffKind;
  selectedLabel: string;
  tooltip: string;
  onCycle: () => void;
};

export type MergeHighlights = {
  previewId: number;
  fields: Partial<Record<MergeField, MergeFieldHighlight>>;
  /** Extend, with a part picked: the seconds of the preview it fills, drawn bright and the rest dimmed. */
  stretch?: [number, number] | null;
};

/** Active merge diff highlights for the preview ActivityPane & activity-summary tile. */
export const mergeFieldHighlights = writable<MergeHighlights | null>(null);

/**
 * How far every page of a Stack reaches, the parts' and the preview's
 * alike, so switching between them keeps the plots and the map still.
 */
export type MergeExtent = {
  /** The parts and the preview it applies to. */
  ids: number[];
  /** The merged span in seconds, which every part fits in. */
  seconds: number;
  /** The longest part's distance in metres; null with none. */
  metres: number | null;
  /** The box around every part's route; null without GPS. */
  bounds: Bounds | null;
};

/** The extent of the Stack being set up, if any. */
export const mergeExtent = writable<MergeExtent | null>(null);

/** `extent` if activity `id` is one of its pages, else null. */
export function mergeExtentFor(extent: MergeExtent | null, id: number | undefined): MergeExtent | null {
  return extent && id !== undefined && extent.ids.includes(id) ? extent : null;
}

/** One merge to set up: the activities in order (the first is the base for Combine). */
export type MergeRequest = {
  ids: number[];
  mode: MergeMode;
  label: string | null;
  /** A duplicate pair: never kept as copies, which would count it twice. */
  noCopies?: boolean;
};

/**
 * One merge in a queue: a request fixed up front, or a staged activity
 * whose merge with the library activity it matches is worked out when its
 * turn comes, since an earlier merge may have replaced that activity.
 */
export type MergeStep = MergeRequest | { staged: number };

export type FullScreen =
  | { kind: "review"; ids: number[] }
  /** Activities whose bike differs from bike maintenance's. */
  | { kind: "bikes" }
  /** Merges in turn; `from` is where to go back to after the last. */
  | { kind: "merge"; queue: MergeStep[]; from: "review" | "library" };

export const fullScreen = writable<FullScreen | null>(null);
/** The review list (a dialog over the tabs). */
export const reviewOpen = writable(false);
/** Activities waiting for review, oldest first. */
export const staged = writable<StagedActivity[]>([]);
/** Pending duplicate merges indexed by the existing library activity id. */
export const pendingMergesByActivity = derived(staged, ($staged) => {
  const map = new Map<number, StagedActivity>();
  for (const s of $staged) {
    if (s.likely_duplicate && !map.has(s.likely_duplicate.id)) {
      map.set(s.likely_duplicate.id, s);
    }
  }
  return map;
});
/** True while fetching staged activities / duplicate matches for the review dialog. */
export const reviewLoading = writable(false);
/** The dialog that scans the watched folders now. */
export const scanOpen = writable(false);
/** Merge labels such as "A1" given in the review, by activity id. */
export const mergeLabels = writable<Record<number, string>>({});

export async function loadStaged(): Promise<StagedActivity[]> {
  if (!inTauri()) return [];
  reviewLoading.set(true);
  try {
    const list = await api.stagedList();
    staged.set(list);
    const ids = new Set(list.map((s) => s.activity.id));
    mergeLabels.update((labels) => Object.fromEntries(Object.entries(labels).filter(([id]) => ids.has(Number(id)))));
    return list;
  } finally {
    reviewLoading.set(false);
  }
}

/** Shows the review list when anything waits and no full-screen view is open. */
export async function openReview(): Promise<void> {
  const list = await loadStaged();
  if (list.length > 0 && get(fullScreen) === null) reviewOpen.set(true);
}

/** Moves staged activities into the library. */
export async function acceptStaged(ids: number[]): Promise<void> {
  if (ids.length === 0) return;
  await api.stagedAccept(ids);
  await loadStaged();
  bumpData();
}

/**
 * Keeps activities offered to merge as activities of their own: the staged
 * ones go into the library, and a duplicate scan no longer pairs them.
 */
export async function keepSeparate(ids: number[]): Promise<void> {
  if (ids.length < 2) return;
  await api.stagedKeepSeparate(ids);
  await loadStaged();
  bumpData();
}

/** Drops staged activities, for now or for good. */
export async function skipStaged(ids: number[], forever: boolean): Promise<void> {
  if (ids.length === 0) return;
  await api.stagedSkip(ids, forever);
  await loadStaged();
  bumpData();
}

export function showFullScreen(view: FullScreen): void {
  reviewOpen.set(false);
  fullScreen.set(view);
}

/** Shared label for the merge comparison action across ReviewDialog, ReviewView, and ActivityPane. */
export const MERGE_CTA_LABEL = "Compare & merge…";

/**
 * The merge a staged activity and the library one it matches call for:
 * Combine for recordings of one session, the library one as the base;
 * Join, in time order, for one that continues the other.
 */
export function duplicateMergeRequest(s: StagedActivity): MergeRequest | null {
  const existing = s.likely_duplicate;
  if (!existing) return null;
  const continues = s.matched?.kind === "continues";
  const first = !continues || existing.start_utc <= s.activity.start_utc;
  return {
    ids: first ? [existing.id, s.activity.id] : [s.activity.id, existing.id],
    mode: continues ? "join" : "combine",
    label: s.activity.name,
    noCopies: true,
  };
}

/**
 * The request `step` calls for now, given the activities waiting for
 * review and those earlier merges removed; null to skip it, when its
 * staged activity is no longer waiting or it needs a removed activity.
 */
export function resolveMergeStep(step: MergeStep, list: StagedActivity[], removed: ReadonlySet<number>): MergeRequest | null {
  const request = "staged" in step ? stagedMergeRequest(step.staged, list) : step;
  return request && !request.ids.some((id) => removed.has(id)) ? request : null;
}

function stagedMergeRequest(id: number, list: StagedActivity[]): MergeRequest | null {
  const s = list.find((s) => s.activity.id === id);
  return s ? duplicateMergeRequest(s) : null;
}

/** The first step from `from` on that still calls for a merge, with its index. */
export function nextMergeStep(
  queue: MergeStep[],
  from: number,
  list: StagedActivity[],
  removed: ReadonlySet<number>,
): { index: number; request: MergeRequest } | null {
  for (let index = from; index < queue.length; index++) {
    const request = resolveMergeStep(queue[index], list, removed);
    if (request) return { index, request };
  }
  return null;
}

/** Opens the colour-coded side-by-side merge view for a staged duplicate pair. */
export function openDuplicateMerge(s: StagedActivity, from: "review" | "library"): void {
  const request = duplicateMergeRequest(s);
  if (request) showFullScreen({ kind: "merge", queue: [request], from });
}

/** Closes the full-screen view, back to the review list if it came from there. */
export function closeFullScreen(): void {
  const was = get(fullScreen);
  fullScreen.set(null);
  bumpData();
  if (was?.kind === "review" || (was?.kind === "merge" && was.from === "review")) void openReview();
}
