// Browser-style back/forward navigation history across tabs, pages,
// selected activities/segments, overview ranges, and modal overlays
// (CP Gantt timeline, CP Fit dialog, Season Gantt timeline).

import { derived, get, writable } from "svelte/store";
import type { Readable, Writable } from "svelte/store";
import type { SavedCpFit, Sport } from "../api/bindings";
import { rangeChoice, selectedActivity, selectedPages, selectedSegment, tab } from "./context";
import type { RangeChoice, Tab } from "./context";

export type OverlayState =
  | { kind: "cp-timeline"; sport?: Sport }
  | { kind: "cp-fit"; fit: SavedCpFit | null }
  | { kind: "season-gantt" }
  | null;

export interface NavEntry {
  tab: Tab;
  selectedPages: Record<string, string>;
  selectedActivity: number | null;
  selectedSegment: number | null;
  rangeChoice: RangeChoice;
  overlay: OverlayState;
}

export interface NavStores {
  tab: Writable<Tab>;
  selectedPages: Writable<Record<string, string>>;
  selectedActivity: Writable<number | null>;
  selectedSegment: Writable<number | null>;
  rangeChoice: Writable<RangeChoice>;
  activeOverlay: Writable<OverlayState>;
}

export interface HistoryState {
  entries: NavEntry[];
  index: number;
}

export const MAX_HISTORY = 100;

/** Currently open navigable screen overlay (CP timeline, CP fit, Season timeline). */
export const activeOverlay: Writable<OverlayState> = writable(null);

function cloneRangeChoice(r: RangeChoice): RangeChoice {
  return { ...r, range: { ...r.range } };
}

function cloneOverlay(o: OverlayState): OverlayState {
  if (!o) return null;
  if (o.kind === "cp-timeline") return { kind: "cp-timeline", sport: o.sport };
  if (o.kind === "cp-fit") return { kind: "cp-fit", fit: o.fit };
  return { kind: "season-gantt" };
}

export function rangeKey(r: RangeChoice): string {
  if (r.type === "season") return `season:${r.id}:${r.range.from}:${r.range.to}`;
  if (r.type === "rolling") return `rolling:${r.key}:${r.range.from}:${r.range.to}`;
  return `custom:${r.id ?? ""}:${r.range.from}:${r.range.to}`;
}

export function overlayKey(o: OverlayState): string {
  if (!o) return "";
  if (o.kind === "cp-timeline") return `cp-timeline:${o.sport ?? "bike"}`;
  if (o.kind === "cp-fit") return `cp-fit:${o.fit?.id ?? "new"}`;
  return "season-gantt";
}

/**
 * Structural key of the visible screen represented by an entry.
 * Only includes state visible on the entry's active tab plus any open overlay.
 */
export function navKey(e: NavEntry): string {
  const page = e.selectedPages[e.tab] ?? "";
  const scope =
    e.tab === "activities"
      ? `act:${e.selectedActivity ?? ""}`
      : e.tab === "overview"
        ? `rng:${rangeKey(e.rangeChoice)}`
        : e.tab === "segments"
          ? `seg:${e.selectedSegment ?? ""}`
          : "";
  return `${e.tab}|${page}|${scope}|${overlayKey(e.overlay)}`;
}

/**
 * True when `next` merely fills in an async initial selection (first activity,
 * default page, or first segment) on the same screen, so it should replace the
 * current history entry rather than pushing an empty screen behind it.
 */
function isInitialFill(prev: NavEntry, next: NavEntry): boolean {
  if (prev.tab !== next.tab) return false;
  if (overlayKey(prev.overlay) !== overlayKey(next.overlay)) return false;

  const prevPage = prev.selectedPages[prev.tab];
  const nextPage = next.selectedPages[next.tab];
  const pageSameOrFilled = prevPage === nextPage || (prevPage === undefined && nextPage !== undefined);
  if (!pageSameOrFilled) return false;

  if (prev.tab === "activities") {
    const actSameOrFilled =
      prev.selectedActivity === next.selectedActivity ||
      (prev.selectedActivity === null && next.selectedActivity !== null);
    return actSameOrFilled && (prevPage !== nextPage || prev.selectedActivity !== next.selectedActivity);
  }

  if (prev.tab === "segments") {
    const segSameOrFilled =
      prev.selectedSegment === next.selectedSegment ||
      (prev.selectedSegment === null && next.selectedSegment !== null);
    return segSameOrFilled && (prevPage !== nextPage || prev.selectedSegment !== next.selectedSegment);
  }

  if (prev.tab === "overview") {
    return rangeKey(prev.rangeChoice) === rangeKey(next.rangeChoice) && prevPage !== nextPage;
  }

  return false;
}

export interface NavigationController {
  state: Readable<HistoryState>;
  canGoBack: Readable<boolean>;
  canGoForward: Readable<boolean>;
  backLabel: Readable<string | null>;
  forwardLabel: Readable<string | null>;
  start(): () => void;
  goBack(): boolean;
  goForward(): boolean;
  openOverlay(next: OverlayState): void;
  closeOverlay(): void;
  replaceOverlay(next: OverlayState): void;
  replaceRangeChoice(next: RangeChoice): void;
  flush(): void;
  reset(): void;
}

const TAB_LABELS: Record<Tab, string> = {
  activities: "Activities",
  overview: "Overview",
  calendar: "Calendar",
  plan: "Plan",
  segments: "Segments",
  athlete: "Athlete",
};

/** Human-readable label for a history entry (used in Back/Forward tooltips). */
export function entryLabel(entry: NavEntry): string {
  if (entry.overlay) {
    if (entry.overlay.kind === "cp-timeline") return "CP timeline";
    if (entry.overlay.kind === "cp-fit") {
      return entry.overlay.fit ? `CP fit (${Math.round(entry.overlay.fit.fit.cp)} W)` : "Fit CP";
    }
    if (entry.overlay.kind === "season-gantt") return "Seasons timeline";
  }
  if (entry.tab === "overview") return `Overview (${entry.rangeChoice.name})`;
  return TAB_LABELS[entry.tab] ?? entry.tab;
}

export function createNavigationController(stores: NavStores): NavigationController {
  const snapshot = (): NavEntry => ({
    tab: get(stores.tab),
    selectedPages: { ...get(stores.selectedPages) },
    selectedActivity: get(stores.selectedActivity),
    selectedSegment: get(stores.selectedSegment),
    rangeChoice: cloneRangeChoice(get(stores.rangeChoice)),
    overlay: cloneOverlay(get(stores.activeOverlay)),
  });

  const state = writable<HistoryState>({ entries: [snapshot()], index: 0 });
  const canGoBack = derived(state, (s) => s.index > 0);
  const canGoForward = derived(state, (s) => s.index < s.entries.length - 1);
  const backLabel = derived(state, (s) => (s.index > 0 ? entryLabel(s.entries[s.index - 1]) : null));
  const forwardLabel = derived(state, (s) =>
    s.index < s.entries.length - 1 ? entryLabel(s.entries[s.index + 1]) : null,
  );

  let restoring = false;
  let pendingCommit = false;
  let overlayTouchedThisTick = false;
  let replaceNextCommit = false;

  function commitNow() {
    pendingCommit = false;
    overlayTouchedThisTick = false;
    const forceReplace = replaceNextCommit;
    replaceNextCommit = false;
    if (restoring) return;

    const next = snapshot();
    state.update((s) => {
      const cur = s.entries[s.index];
      if (!cur) return { entries: [next], index: 0 };

      if (navKey(cur) === navKey(next)) {
        // Keep latest non-visible context fields synced on the current entry.
        const entries = [...s.entries];
        entries[s.index] = next;
        return { entries, index: s.index };
      }

      if (forceReplace || isInitialFill(cur, next)) {
        const entries = [...s.entries];
        entries[s.index] = next;
        return { entries, index: s.index };
      }

      const trimmed = s.entries.slice(0, s.index + 1);
      trimmed.push(next);
      const capped = trimmed.length > MAX_HISTORY ? trimmed.slice(trimmed.length - MAX_HISTORY) : trimmed;
      return { entries: capped, index: capped.length - 1 };
    });
  }

  function scheduleCommit() {
    if (restoring || pendingCommit) return;
    pendingCommit = true;
    queueMicrotask(() => {
      if (pendingCommit) commitNow();
    });
  }

  function applyEntry(entry: NavEntry) {
    restoring = true;
    pendingCommit = false;
    overlayTouchedThisTick = false;
    replaceNextCommit = false;
    try {
      if (get(stores.tab) !== entry.tab) stores.tab.set(entry.tab);

      const curPages = get(stores.selectedPages);
      const mergedPages = { ...curPages, ...entry.selectedPages };
      const pagesChanged = Object.keys(mergedPages).some((k) => curPages[k] !== mergedPages[k]);
      if (pagesChanged) stores.selectedPages.set(mergedPages);

      if (get(stores.selectedActivity) !== entry.selectedActivity) {
        stores.selectedActivity.set(entry.selectedActivity);
      }
      if (get(stores.selectedSegment) !== entry.selectedSegment) {
        stores.selectedSegment.set(entry.selectedSegment);
      }
      if (rangeKey(get(stores.rangeChoice)) !== rangeKey(entry.rangeChoice)) {
        stores.rangeChoice.set(cloneRangeChoice(entry.rangeChoice));
      }
      if (overlayKey(get(stores.activeOverlay)) !== overlayKey(entry.overlay)) {
        stores.activeOverlay.set(cloneOverlay(entry.overlay));
      }
    } finally {
      restoring = false;
    }
  }

  function goBack(): boolean {
    if (pendingCommit) commitNow();
    const s = get(state);
    if (s.index <= 0) return false;
    const nextIndex = s.index - 1;
    state.set({ entries: s.entries, index: nextIndex });
    applyEntry(s.entries[nextIndex]);
    return true;
  }

  function goForward(): boolean {
    if (pendingCommit) commitNow();
    const s = get(state);
    if (s.index >= s.entries.length - 1) return false;
    const nextIndex = s.index + 1;
    state.set({ entries: s.entries, index: nextIndex });
    applyEntry(s.entries[nextIndex]);
    return true;
  }

  function openOverlay(next: OverlayState) {
    if (pendingCommit) commitNow();
    overlayTouchedThisTick = true;
    stores.activeOverlay.set(cloneOverlay(next));
    commitNow();
  }

  function closeOverlay() {
    if (get(stores.activeOverlay) === null) return;
    if (pendingCommit) commitNow();
    overlayTouchedThisTick = true;
    stores.activeOverlay.set(null);
    commitNow();
  }

  function replaceOverlay(next: OverlayState) {
    if (pendingCommit) commitNow();
    overlayTouchedThisTick = true;
    replaceNextCommit = true;
    stores.activeOverlay.set(cloneOverlay(next));
    commitNow();
  }

  function replaceRangeChoice(next: RangeChoice) {
    if (pendingCommit) commitNow();
    replaceNextCommit = true;
    stores.rangeChoice.set(cloneRangeChoice(next));
    commitNow();
  }

  function start(): () => void {
    state.set({ entries: [snapshot()], index: 0 });
    let lastTab = get(stores.tab);

    const unsubs: (() => void)[] = [];
    let initialized = false;

    unsubs.push(
      stores.tab.subscribe((t) => {
        if (!initialized) return;
        const tabChanged = t !== lastTab;
        lastTab = t;
        if (!restoring && tabChanged && !overlayTouchedThisTick && get(stores.activeOverlay) !== null) {
          stores.activeOverlay.set(null);
        }
        scheduleCommit();
      }),
    );
    unsubs.push(
      stores.selectedPages.subscribe(() => {
        if (!initialized) return;
        scheduleCommit();
      }),
    );
    unsubs.push(
      stores.selectedActivity.subscribe(() => {
        if (!initialized) return;
        scheduleCommit();
      }),
    );
    unsubs.push(
      stores.selectedSegment.subscribe(() => {
        if (!initialized) return;
        scheduleCommit();
      }),
    );
    unsubs.push(
      stores.rangeChoice.subscribe(() => {
        if (!initialized) return;
        scheduleCommit();
      }),
    );
    unsubs.push(
      stores.activeOverlay.subscribe(() => {
        if (!initialized) return;
        scheduleCommit();
      }),
    );

    initialized = true;
    return () => {
      pendingCommit = false;
      for (const u of unsubs) u();
    };
  }

  function reset() {
    pendingCommit = false;
    overlayTouchedThisTick = false;
    replaceNextCommit = false;
    state.set({ entries: [snapshot()], index: 0 });
  }

  return {
    state,
    canGoBack,
    canGoForward,
    backLabel,
    forwardLabel,
    start,
    goBack,
    goForward,
    openOverlay,
    closeOverlay,
    replaceOverlay,
    replaceRangeChoice,
    flush: commitNow,
    reset,
  };
}

export const navigation = createNavigationController({
  tab,
  selectedPages,
  selectedActivity,
  selectedSegment,
  rangeChoice,
  activeOverlay,
});

export const navHistory = navigation.state;
export const canGoBack = navigation.canGoBack;
export const canGoForward = navigation.canGoForward;
export const backLabel = navigation.backLabel;
export const forwardLabel = navigation.forwardLabel;
export const initNavigationHistory = navigation.start;
export const goBack = navigation.goBack;
export const goForward = navigation.goForward;
export const openOverlay = navigation.openOverlay;
export const closeOverlay = navigation.closeOverlay;
export const replaceOverlay = navigation.replaceOverlay;
export const replaceRangeChoice = navigation.replaceRangeChoice;
