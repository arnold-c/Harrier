// Actions and their key bindings. Every command a user can run has an id
// here. The component that can run it registers a handler while mounted
// (`onActions`); key presses and menu items run it through `runAction`.
// Bindings are the defaults overlaid with the user's changes, which are
// saved as the `keybindings` setting. Menu items take the first chord of
// their action as their accelerator, and the menu handles that chord.
// Actions that only run on certain screens may share chords with actions
// that never run on the same screen (see `scopeOf`).

import { get, writable } from "svelte/store";
import { api, hasMenuBar, inTauri } from "../api/client";
import { popupOpen } from "../lib/escape";
import { fuzzyScore } from "../lib/fuzzy";
import { SYSTEM_CHORDS, actsInFields, chordOf, formatChord, isTextEntry } from "../lib/keys";

export const GROUPS = ["Go", "File", "View", "Athlete", "Pages", "Activities", "Merge", "Calendar", "Overview", "Segments"] as const;
export type Group = (typeof GROUPS)[number];

const action = <const I extends string>(id: I, label: string, group: Group, keys: string[] = [], menu = false) => ({ id, label, group, keys, menu });

const PAGE_NUMBERS = [1, 2, 3, 4, 5, 6, 7, 8, 9] as const;

export const ACTIONS = [
  action("tab-activities", "Activities tab", "Go", ["Cmd+1"]),
  action("tab-overview", "Overview tab", "Go", ["Cmd+2"]),
  action("tab-calendar", "Calendar tab", "Go", ["Cmd+3"]),
  action("tab-plan", "Plan tab", "Go", ["Cmd+4"]),
  action("tab-segments", "Segments tab", "Go", ["Cmd+5"]),
  action("tab-athlete", "Athlete tab", "Go", ["Cmd+6"]),
  action("settings", "Settings…", "Go", ["Cmd+Comma"], true),
  action("tab-next", "Next tab", "Go"),
  action("tab-previous", "Previous tab", "Go"),
  action("nav-back", "Back", "Go", ["Cmd+BracketLeft", "Ctrl+BracketLeft"]),
  action("nav-forward", "Forward", "Go", ["Cmd+BracketRight", "Ctrl+BracketRight"]),
  action("search", "Search…", "Go", ["Cmd+K"], true),
  action("sidebar-toggle", "Show or hide the sidebar", "Go"),

  action("import-files", "Import files…", "File", ["Cmd+O"], true),
  action("import-folder", "Import folder…", "File", ["Shift+Cmd+O"], true),
  action("import-gc-athlete", "Import GoldenCheetah athlete…", "File", [], true),
  action("import-scan", "Scan watched folders…", "File", [], true),
  action("garmin-sync", "Sync Garmin Connect", "File", [], true),
  action("duplicates-scan", "Scan library for duplicates…", "File", [], true),
  action("export-library", "Export library…", "File", [], true),
  action("recompute-metrics", "Recompute out-of-date metrics", "File"),
  action("recompute-every-athlete", "Recompute metrics for every athlete", "File", [], true),
  action("import-review", "Review new activities…", "File"),

  action("zoom-in", "Zoom in", "View", ["Cmd+Equal", "Shift+Cmd+Equal"]),
  action("zoom-out", "Zoom out", "View", ["Cmd+Minus"]),
  action("zoom-reset", "Actual size", "View", ["Cmd+0"]),
  action("text-larger", "Larger text", "View", ["Alt+Cmd+Equal", "Alt+Shift+Cmd+Equal"]),
  action("text-smaller", "Smaller text", "View", ["Alt+Cmd+Minus"]),
  action("text-reset", "Default text size", "View", ["Alt+Cmd+0"]),
  action("units-toggle", "Switch metric and imperial units", "View"),

  action("athlete-new", "New athlete…", "Athlete", [], true),
  action("athlete-settings", "Athlete settings…", "Athlete", [], true),
  action("body-import", "Import body metrics…", "Athlete", [], true),
  action("thresholds-edit", "Edit thresholds…", "Athlete", [], true),
  action("zones-bike-power", "Edit bike power zones…", "Athlete", [], true),
  action("zones-run-power", "Edit run power zones…", "Athlete", [], true),
  action("zones-run-pace", "Edit run pace zones…", "Athlete", [], true),
  action("zones-hr", "Edit heart rate zones…", "Athlete", [], true),

  action("page-next", "Next page", "Pages"),
  action("page-previous", "Previous page", "Pages"),
  ...PAGE_NUMBERS.map((n) => action(`page-${n}`, `Page ${n}`, "Pages")),
  action("page-edit", "Edit page, or stop editing", "Pages"),
  action("page-add-tile", "Add tile…", "Pages"),
  action("page-new-chart-script", "New chart script…", "Pages"),
  action("page-save", "Save page", "Pages"),
  action("page-cancel", "Discard page changes", "Pages"),
  // ⌘Z and ⇧⌘Z also run these on a page (PageView), as they are the menu's.
  action("page-undo", "Undo the last change to the page", "Pages"),
  action("page-redo", "Redo a page change", "Pages"),
  action("page-new", "New page…", "Pages"),
  action("page-rename", "Rename page…", "Pages"),
  action("page-export", "Export page…", "Pages"),
  action("page-reset", "Reset or delete page…", "Pages"),

  action("activity-next", "Next activity", "Activities"),
  action("activity-previous", "Previous activity", "Activities"),
  action("activity-find", "Search the activity list", "Activities"),
  action("activity-filters-clear", "Clear the list's search and filters", "Activities"),
  action("activity-discover-routes", "Discover routes: list activities that could become one", "Activities"),
  action("activity-rename", "Rename activity…", "Activities"),
  action("activity-delete", "Delete activity…", "Activities"),
  action("activity-merge", "Merge with other activities…", "Activities", [], true),
  action("activity-group", "Group the picked activities, or the shown one with others…", "Activities", [], true),
  action("activity-edit-picked", "Edit the picked activities' details…", "Activities"),
  action("x-axis-toggle", "Switch the x axis between time and distance", "Activities"),
  action("selection-clear", "Clear the selection", "Activities", ["Escape"]),
  action("selection-segment", "Create a segment from the selection…", "Activities"),
  action("selection-test", "Add the selection as a test interval", "Activities"),
  action("replay-toggle", "Play or pause the replay", "Activities"),

  action("merge-mode-toggle", "Switch between stacking and extending", "Merge", ["Tab"]),
  action("merge-commit", "Confirm and merge", "Merge", ["Cmd+Enter"]),

  action("calendar-previous", "A week or month earlier", "Calendar", ["ArrowLeft"]),
  action("calendar-next", "A week or month later", "Calendar", ["ArrowRight"]),
  action("calendar-today", "Today", "Calendar"),
  action("calendar-mode", "Switch between month and week", "Calendar"),

  action("season-next", "Next season", "Overview"),
  action("season-previous", "Previous season", "Overview"),
  action("season-reverse-order", "Reverse season order", "Overview"),
  action("season-new", "New season…", "Overview"),
  action("event-new", "New event…", "Overview"),
  action("fit-cp", "Fit critical power…", "Overview"),

  action("segment-next", "Next segment", "Segments"),
  action("segment-previous", "Previous segment", "Segments"),
  action("segment-rename", "Rename segment…", "Segments"),
  action("segment-rematch", "Rematch segment", "Segments"),
  action("segment-delete", "Delete segment…", "Segments"),
  action("segments-review", "Review unconfirmed segments…", "Segments"),
];

export type ActionId = (typeof ACTIONS)[number]["id"];
export type ActionDef = (typeof ACTIONS)[number];
/** Chords per action. */
export type Bindings = Record<string, string[]>;

/**
 * Where an action can run: anywhere, or only on these screens (the tabs,
 * plus the full-screen review and merge screens).
 */
export type Scope = "anywhere" | readonly string[];

const GROUP_SCOPES: Record<Group, Scope> = {
  Go: "anywhere",
  File: "anywhere",
  View: "anywhere",
  Athlete: "anywhere",
  Pages: ["activities", "overview", "segments", "athlete", "review"],
  Activities: ["activities", "review"],
  Merge: ["merge"],
  Calendar: ["calendar"],
  Overview: ["overview"],
  Segments: ["segments"],
};

/** Actions that run somewhere other than their group's screens. */
const SCOPES: Partial<Record<ActionId, Scope>> = {
  // The app shell runs it.
  "segments-review": "anywhere",
  // Maps also show on segment pages.
  "replay-toggle": ["activities", "review", "segments"],
};

const BY_ID = new Map<string, ActionDef>(ACTIONS.map((a) => [a.id, a]));
const MENU_IDS = ACTIONS.filter((a) => a.menu).map((a) => a.id);

export const DEFAULT_BINDINGS: Bindings = Object.fromEntries(ACTIONS.map((a) => [a.id, a.keys]));

export function actionLabel(id: string): string {
  return BY_ID.get(id)?.label ?? id;
}

export function actionGroup(id: string): Group | null {
  return BY_ID.get(id)?.group ?? null;
}

/** Where an action can run; menu items run anywhere, since the menu takes their chords on every screen. */
export function scopeOf(id: string): Scope {
  const a = BY_ID.get(id);
  if (!a || a.menu) return "anywhere";
  return SCOPES[a.id] ?? GROUP_SCOPES[a.group];
}

/** Whether two actions can run on the same screen, so cannot share a chord. */
export function overlap(a: string, b: string): boolean {
  const [sa, sb] = [scopeOf(a), scopeOf(b)];
  return sa === "anywhere" || sb === "anywhere" || sa.some((s) => sb.includes(s));
}

export interface KeybindConflict {
  chord: string;
  actionIds: string[];
  systemAction?: string;
}

const sameChords = (a: string[], b: string[]) => a.length === b.length && a.every((c, i) => c === b[i]);

/** The defaults with saved changes applied; unknown actions and malformed entries are ignored. */
export function withOverrides(saved: unknown, defaults: Bindings = DEFAULT_BINDINGS): Bindings {
  const out = { ...defaults };
  if (!saved || typeof saved !== "object") return out;
  for (const [id, chords] of Object.entries(saved)) {
    if (id in defaults && Array.isArray(chords)) out[id] = chords.filter((c): c is string => typeof c === "string");
  }
  return out;
}

/** The actions whose chords differ from the defaults, to save. */
export function overrides(bindings: Bindings, defaults: Bindings = DEFAULT_BINDINGS): Bindings {
  return Object.fromEntries(Object.entries(bindings).filter(([id, chords]) => !sameChords(chords, defaults[id] ?? [])));
}

export function isDefault(bindings: Bindings, id: string, defaults: Bindings = DEFAULT_BINDINGS): boolean {
  return sameChords(bindings[id] ?? [], defaults[id] ?? []);
}

/** The action a chord runs, if any. */
export function actionFor(bindings: Bindings, chord: string): string | null {
  return Object.keys(bindings).find((id) => bindings[id].includes(chord)) ?? null;
}

/** Every action currently bound to a chord, in catalogue order. */
export function actionsFor(bindings: Bindings, chord: string): string[] {
  return Object.keys(bindings).filter((id) => bindings[id]?.includes(chord));
}

/** The other actions bound to a chord that can run where `id` can. */
export function clashesFor(bindings: Bindings, chord: string, id: string): string[] {
  return actionsFor(bindings, chord).filter((x) => x !== id && overlap(x, id));
}

/**
 * Finds all conflicting bindings grouped by chord: actions sharing a chord
 * that can run on the same screen, or any action on a macOS menu-bar
 * system chord.
 */
export function findConflicts(bindings: Bindings): KeybindConflict[] {
  const chords = [...new Set(Object.values(bindings).flat())];
  return chords.flatMap((chord): KeybindConflict[] => {
    const bound = actionsFor(bindings, chord);
    const systemAction = SYSTEM_CHORDS[chord];
    const actionIds = systemAction ? bound : bound.filter((id) => clashesFor(bindings, chord, id).length > 0);
    if (actionIds.length === 0) return [];
    return [systemAction ? { chord, actionIds, systemAction } : { chord, actionIds }];
  });
}

/** Binds a chord to an action, taking it from any action that can run on the same screen. */
export function assign(bindings: Bindings, id: string, chord: string): Bindings {
  const out = Object.fromEntries(
    Object.entries(bindings).map(([k, chords]) => [k, k !== id && overlap(k, id) ? chords.filter((c) => c !== chord) : chords]),
  );
  out[id] = [...(out[id] ?? []).filter((c) => c !== chord), chord];
  return out;
}

/** Adds a chord to an action without removing it from other actions. */
export function addChord(bindings: Bindings, id: string, chord: string): Bindings {
  const cur = bindings[id] ?? [];
  if (cur.includes(chord)) return bindings;
  return { ...bindings, [id]: [...cur, chord] };
}

export function unassign(bindings: Bindings, id: string, chord: string): Bindings {
  return { ...bindings, [id]: (bindings[id] ?? []).filter((c) => c !== chord) };
}

/** A hint for a button's title, such as " (⌘K)", from the action's first chord. */
export function shortcutHint(bindings: Bindings, id: ActionId): string {
  const chord = bindings[id]?.[0];
  return chord ? ` (${formatChord(chord)})` : "";
}

export const bindings = writable<Bindings>(DEFAULT_BINDINGS);

export async function loadBindings(): Promise<void> {
  const next = withOverrides(inTauri() ? await api.settingsGet("keybindings") : null);
  bindings.set(next);
  await syncMenu(next);
}

export async function saveBindings(next: Bindings): Promise<void> {
  bindings.set(next);
  if (!inTauri()) return;
  await api.settingsSet("keybindings", overrides(next));
  await syncMenu(next);
}

async function syncMenu(b: Bindings): Promise<void> {
  if (!hasMenuBar()) return;
  await api.setMenuShortcuts(MENU_IDS.map((id) => ({ id, accelerator: b[id]?.[0] ?? null })));
}

type Handler = () => unknown;
const handlers = new Map<string, Handler[]>();

/**
 * Registers handlers while a component can run them; returns the
 * unregistering function. The most recent handler for an action wins.
 */
export function onActions(map: Partial<Record<ActionId, Handler>>): () => void {
  const entries = Object.entries(map) as [string, Handler][];
  for (const [id, h] of entries) handlers.set(id, [...(handlers.get(id) ?? []), h]);
  return () => {
    for (const [id, h] of entries) handlers.set(id, (handlers.get(id) ?? []).filter((x) => x !== h));
  };
}

/**
 * Runs an action; false when nothing on screen can run it, or its handler
 * returns false for having nothing to do (so the key press goes on to
 * whatever else uses it).
 */
export function runAction(id: string): boolean {
  const h = handlers.get(id)?.at(-1);
  if (!h) return false;
  return h() !== false;
}

/** Whether something on screen can run an action now. */
export function canRun(id: string): boolean {
  return (handlers.get(id)?.length ?? 0) > 0;
}

/**
 * The actions the search palette offers for a query, best first: those
 * something on screen can run, bar the palette's own. Each word of the
 * query must appear in the label or group (so "file" finds the File
 * menu's items); `loose` lets letters be skipped too, and lists every
 * action for a blank query.
 */
export function matchActions(query: string, loose: boolean, runnable: (id: string) => boolean = canRun): ActionDef[] {
  const offered = ACTIONS.filter((a) => a.id !== "search" && runnable(a.id));
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return loose ? offered : [];
  return offered
    .map((a, i) => ({ a, i, text: `${a.label} ${a.group}` }))
    .filter(({ text }) => loose || words.every((w) => text.toLowerCase().includes(w)))
    .map((m) => ({ ...m, score: fuzzyScore(query, m.text) }))
    .filter((m): m is typeof m & { score: number } => m.score !== null)
    .sort((x, y) => y.score - x.score || x.i - y.i)
    .map((m) => m.a);
}

let recording = false;

/** While recording a new chord, key presses run nothing. */
export function setRecording(on: boolean): void {
  recording = on;
}

/** The window's key handler: runs the action bound to the chord pressed. */
export function handleKey(e: KeyboardEvent): void {
  if (recording || e.defaultPrevented || e.isComposing) return;
  const chord = chordOf(e);
  if (!chord || (isTextEntry(e.target) && !actsInFields(chord))) return;
  // Escape closes the topmost popup before it does anything else.
  if (chord === "Escape" && popupOpen()) return;
  const b = get(bindings);
  const ids = actionsFor(b, chord);
  // A menu item with this chord as its accelerator runs it. A browser
  // showing a server's pages has no menu bar: the page runs them.
  if (hasMenuBar() && ids.some((id) => BY_ID.get(id)?.menu && b[id][0] === chord)) return;
  // Actions sharing a chord run on different screens, so at most one has a handler.
  if (ids.some((id) => runAction(id))) e.preventDefault();
}
