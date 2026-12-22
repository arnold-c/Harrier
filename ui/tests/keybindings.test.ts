import { afterEach, describe, expect, it } from "vitest";
import {
  ACTIONS,
  DEFAULT_BINDINGS,
  actionFor,
  actionsFor,
  addChord,
  assign,
  bindings,
  clashesFor,
  findConflicts,
  handleKey,
  canRun,
  isDefault,
  matchActions,
  onActions,
  overlap,
  overrides,
  runAction,
  setRecording,
  unassign,
  withOverrides,
} from "../src/app/actions";
import { SYSTEM_CHORDS, actsInFields, chordOf, formatChord } from "../src/lib/keys";
import { escapeClose } from "../src/lib/escape";

const key = (code: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}, key = "") => ({
  code,
  key,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  metaKey: false,
  ...mods,
});

describe("key chords", () => {
  it("names physical keys with modifiers in macOS order", () => {
    expect(chordOf(key("KeyK", { metaKey: true }))).toBe("Cmd+K");
    expect(chordOf(key("Digit1", { metaKey: true, shiftKey: true }))).toBe("Shift+Cmd+1");
    // ⌥ changes e.key on macOS, not e.code.
    expect(chordOf(key("Equal", { altKey: true, metaKey: true }, "≠"))).toBe("Alt+Cmd+Equal");
    expect(chordOf(key("Comma", { ctrlKey: true }))).toBe("Ctrl+Comma");
    expect(chordOf(key("ArrowLeft"))).toBe("ArrowLeft");
  });

  it("ignores modifiers pressed on their own", () => {
    expect(chordOf(key("MetaLeft", { metaKey: true }))).toBeNull();
    expect(chordOf(key("ShiftRight", { shiftKey: true }))).toBeNull();
  });

  it("falls back to the key when there is no code", () => {
    expect(chordOf(key("", { metaKey: true }, "k"))).toBe("Cmd+K");
  });

  it("formats chords with macOS symbols", () => {
    expect(formatChord("Shift+Cmd+O")).toBe("⇧⌘O");
    expect(formatChord("Cmd+Comma")).toBe("⌘,");
    expect(formatChord("Alt+Cmd+Equal")).toBe("⌥⌘=");
    expect(formatChord("ArrowDown")).toBe("↓");
  });

  it("acts in text fields only with ⌘ or ⌃ and not on caret keys", () => {
    expect(actsInFields("Cmd+K")).toBe(true);
    expect(actsInFields("Ctrl+E")).toBe(true);
    expect(actsInFields("E")).toBe(false);
    expect(actsInFields("Alt+E")).toBe(false);
    expect(actsInFields("Cmd+ArrowLeft")).toBe(false);
  });
});

describe("action catalogue", () => {
  it("has unique ids, and no chord on two actions", () => {
    const ids = ACTIONS.map((a) => a.id);
    expect(new Set(ids).size).toBe(ids.length);
    const chords = ACTIONS.flatMap((a) => a.keys);
    expect(new Set(chords).size).toBe(chords.length);
  });

  it("opens settings with ⌘, and leaves page and view actions unbound", () => {
    expect(actionFor(DEFAULT_BINDINGS, "Cmd+Comma")).toBe("settings");
    const bound = ["calendar-previous", "calendar-next", "selection-clear"];
    expect(actionFor(DEFAULT_BINDINGS, "Escape")).toBe("selection-clear");
    for (const a of ACTIONS.filter((a) => ["Pages", "Activities", "Calendar", "Overview", "Segments"].includes(a.group) && !bound.includes(a.id))) {
      expect(a.keys, a.id).toEqual([]);
    }
  });

  it("steps through the calendar with the arrow keys by default", () => {
    expect(actionFor(DEFAULT_BINDINGS, "ArrowLeft")).toBe("calendar-previous");
    expect(actionFor(DEFAULT_BINDINGS, "ArrowRight")).toBe("calendar-next");
  });

  it("switches the merge mode with Tab by default", () => {
    expect(actionFor(DEFAULT_BINDINGS, "Tab")).toBe("merge-mode-toggle");
  });

  it("merges with ⌘↩ by default", () => {
    expect(actionFor(DEFAULT_BINDINGS, "Cmd+Enter")).toBe("merge-commit");
  });

  it("never binds a menu-bar chord by default", () => {
    for (const c of ACTIONS.flatMap((a) => a.keys)) expect(SYSTEM_CHORDS[c], c).toBeUndefined();
  });
});

describe("bindings", () => {
  it("overlays saved changes on the defaults, ignoring unknown actions", () => {
    const b = withOverrides({ "page-edit": ["E"], search: [], gone: ["Cmd+G"], "zoom-in": "Cmd+I" });
    expect(b["page-edit"]).toEqual(["E"]);
    expect(b.search).toEqual([]);
    expect(b).not.toHaveProperty("gone");
    expect(b["zoom-in"]).toEqual(DEFAULT_BINDINGS["zoom-in"]);
    expect(withOverrides(null)).toEqual(DEFAULT_BINDINGS);
  });

  it("saves only what differs from the defaults", () => {
    const b = { ...DEFAULT_BINDINGS, "page-edit": ["E"] };
    expect(overrides(b)).toEqual({ "page-edit": ["E"] });
    expect(overrides(DEFAULT_BINDINGS)).toEqual({});
  });

  it("moves a chord from its old action", () => {
    const b = assign(DEFAULT_BINDINGS, "page-edit", "Cmd+K");
    expect(b["page-edit"]).toEqual(["Cmd+K"]);
    expect(b.search).toEqual([]);
    expect(actionFor(b, "Cmd+K")).toBe("page-edit");
    expect(isDefault(b, "search")).toBe(false);
  });

  it("removes one chord", () => {
    const b = unassign(DEFAULT_BINDINGS, "zoom-in", "Shift+Cmd+Equal");
    expect(b["zoom-in"]).toEqual(["Cmd+Equal"]);
  });

  it("finds all actions bound to a chord and groups conflicts by chord", () => {
    // Reproduces an existing user override colliding with a new default binding.
    const withCollision = withOverrides({
      "tab-previous": ["Cmd+BracketLeft"],
      "tab-next": ["Cmd+BracketRight"],
    });
    expect(actionsFor(withCollision, "Cmd+BracketLeft")).toEqual(["tab-previous", "nav-back"]);
    expect(actionsFor(withCollision, "Cmd+BracketRight")).toEqual(["tab-next", "nav-forward"]);
    expect(actionsFor(withCollision, "Alt+Shift+Cmd+Z")).toEqual([]);

    const conflicts = findConflicts(withCollision);
    expect(conflicts).toEqual([
      { chord: "Cmd+BracketRight", actionIds: ["tab-next", "nav-forward"] },
      { chord: "Cmd+BracketLeft", actionIds: ["tab-previous", "nav-back"] },
    ]);

    // Also flags a system shortcut collision if one exists in saved overrides.
    const withSys = addChord(DEFAULT_BINDINGS, "page-edit", "Cmd+C");
    expect(findConflicts(withSys)).toEqual([
      { chord: "Cmd+C", actionIds: ["page-edit"], systemAction: "Copy" },
    ]);

    // Default catalogue has zero conflicts.
    expect(findConflicts(DEFAULT_BINDINGS)).toEqual([]);
  });

  it("lets actions on different screens share a chord", () => {
    expect(overlap("activity-next", "season-next")).toBe(false);
    expect(overlap("calendar-next", "segment-next")).toBe(false);
    expect(overlap("activity-next", "page-next")).toBe(true);
    expect(overlap("season-next", "tab-next")).toBe(true);
    // Menu items take their chords on every screen.
    expect(overlap("activity-merge", "calendar-next")).toBe(true);

    let b = assign(DEFAULT_BINDINGS, "activity-next", "Ctrl+J");
    b = assign(b, "season-next", "Ctrl+J");
    expect(actionsFor(b, "Ctrl+J")).toEqual(["activity-next", "season-next"]);
    expect(clashesFor(b, "Ctrl+J", "season-next")).toEqual([]);
    expect(findConflicts(b)).toEqual([]);

    // Pages show on the activities tab but not the calendar.
    b = assign(assign(DEFAULT_BINDINGS, "activity-next", "Ctrl+J"), "calendar-next", "Ctrl+J");
    b = addChord(b, "page-next", "Ctrl+J");
    expect(findConflicts(b)).toEqual([{ chord: "Ctrl+J", actionIds: ["page-next", "activity-next"] }]);
    b = assign(b, "page-next", "Ctrl+J");
    expect(actionsFor(b, "Ctrl+J")).toEqual(["page-next", "calendar-next"]);
  });
});

describe("palette actions", () => {
  const all = (_id: string) => true;
  const ids = (query: string, loose: boolean, runnable = all) => matchActions(query, loose, runnable).map((a) => a.id);

  it("finds actions, including menu items, by words of their label or group", () => {
    expect(ids("import folder", false)[0]).toBe("import-folder");
    expect(ids("bike zones", false)).toEqual(["zones-bike-power"]);
    expect(ids("file", false)).toContain("export-library");
  });

  it("skips letters only when loose, and lists everything for a blank loose query", () => {
    expect(ids("imfol", false)).toEqual([]);
    expect(ids("imfol", true)[0]).toBe("import-folder");
    expect(ids("", false)).toEqual([]);
    expect(ids(" ", true)).toHaveLength(ACTIONS.length - 1);
  });

  it("offers only actions something on screen can run, never the palette itself", () => {
    expect(ids("search", true)).not.toContain("search");
    expect(canRun("season-new")).toBe(false);
    expect(ids("new season", false, canRun)).toEqual([]);
    const off = onActions({ "season-new": () => {} });
    expect(ids("new season", false, canRun)).toEqual(["season-new"]);
    off();
  });
});

describe("running actions", () => {
  afterEach(() => {
    bindings.set(DEFAULT_BINDINGS);
    setRecording(false);
  });

  it("runs the latest handler and stops when it unregisters", () => {
    const calls: string[] = [];
    const offA = onActions({ "page-next": () => calls.push("a") });
    const offB = onActions({ "page-next": () => calls.push("b") });
    expect(runAction("page-next")).toBe(true);
    offB();
    runAction("page-next");
    offA();
    expect(runAction("page-next")).toBe(false);
    expect(calls).toEqual(["b", "a"]);
  });

  it("runs the bound action on a key press", () => {
    let edits = 0;
    const off = onActions({ "page-edit": () => edits++ });
    bindings.set(assign(DEFAULT_BINDINGS, "page-edit", "E"));
    const press = (target: EventTarget = document.body) => {
      const e = new KeyboardEvent("keydown", { code: "KeyE", key: "e", cancelable: true });
      Object.defineProperty(e, "target", { value: target });
      handleKey(e);
      return e;
    };
    expect(press().defaultPrevented).toBe(true);
    // Not while typing, nor while recording a shortcut.
    press(document.createElement("input"));
    setRecording(true);
    press();
    expect(edits).toBe(1);
    off();
  });

  it("leaves Escape to popups, and to others when there is nothing to clear", () => {
    bindings.set(DEFAULT_BINDINGS);
    let selected = true;
    const off = onActions({
      "selection-clear": () => {
        if (!selected) return false;
        selected = false;
      },
    });
    const press = () => {
      const e = new KeyboardEvent("keydown", { code: "Escape", key: "Escape", cancelable: true });
      Object.defineProperty(e, "target", { value: document.body });
      handleKey(e);
      return e;
    };
    const popup = document.createElement("div");
    document.body.appendChild(popup);
    const closer = escapeClose(popup, () => {});
    expect(press().defaultPrevented).toBe(false);
    expect(selected).toBe(true);
    closer.destroy();
    popup.remove();
    expect(press().defaultPrevented).toBe(true);
    expect(selected).toBe(false);
    expect(press().defaultPrevented).toBe(false);
    off();
  });

  it("leaves unbound and unhandled keys alone", () => {
    const e = new KeyboardEvent("keydown", { code: "KeyJ", key: "j", metaKey: true, cancelable: true });
    handleKey(e);
    expect(e.defaultPrevented).toBe(false);
  });

  it("exposes season navigation actions in Overview that can be bound and invoked", () => {
    const overviewIds = ACTIONS.filter((a) => a.group === "Overview").map((a) => a.id);
    expect(overviewIds).toContain("season-next");
    expect(overviewIds).toContain("season-previous");

    const calls: string[] = [];
    const off = onActions({
      "season-next": () => calls.push("next"),
      "season-previous": () => calls.push("prev"),
    });
    let b = assign(DEFAULT_BINDINGS, "season-next", "J");
    b = assign(b, "season-previous", "K");
    bindings.set(b);

    const press = (code: string, keyChar: string) => {
      const e = new KeyboardEvent("keydown", { code, key: keyChar, cancelable: true });
      Object.defineProperty(e, "target", { value: document.body });
      handleKey(e);
      return e;
    };

    expect(press("KeyJ", "j").defaultPrevented).toBe(true);
    expect(press("KeyK", "k").defaultPrevented).toBe(true);
    expect(calls).toEqual(["next", "prev"]);
    off();
  });

  it("runs whichever action sharing a chord the screen shown can run", () => {
    const calls: string[] = [];
    let b = assign(DEFAULT_BINDINGS, "activity-next", "Ctrl+J");
    b = assign(b, "season-next", "Ctrl+J");
    bindings.set(b);
    const press = () => {
      const e = new KeyboardEvent("keydown", { code: "KeyJ", key: "j", ctrlKey: true, cancelable: true });
      Object.defineProperty(e, "target", { value: document.body });
      handleKey(e);
      return e;
    };

    const offOverview = onActions({ "season-next": () => calls.push("season") });
    expect(press().defaultPrevented).toBe(true);
    offOverview();
    const offActivities = onActions({ "activity-next": () => calls.push("activity") });
    press();
    offActivities();
    expect(press().defaultPrevented).toBe(false);
    expect(calls).toEqual(["season", "activity"]);
  });
});
