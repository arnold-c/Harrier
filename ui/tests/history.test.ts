import { get, writable } from "svelte/store";
import { describe, expect, it } from "vitest";
import type { SavedCpFit } from "../src/api/bindings";
import { DEFAULT_BINDINGS, actionFor, handleKey, onActions } from "../src/app/actions";
import { rolling } from "../src/state/context";
import type { RangeChoice, Tab } from "../src/state/context";
import { MAX_HISTORY, createNavigationController } from "../src/state/history";
import type { OverlayState } from "../src/state/history";

function makeFit(id: number, cp = 290): SavedCpFit {
  return {
    id,
    created_at: 1_700_000_000 + id,
    sport: "bike",
    sub_sport: null,
    request: {
      sport: "bike",
      sub_sport: null,
      season_id: null,
      from: "2024-01-01",
      to: "2024-06-30",
      source: "all",
      model: "extended",
      window_min_s: 3,
      window_max_s: 3600,
      excluded: [],
    },
    fit: {
      model: "extended",
      cp,
      w_prime: 18_000,
      pmax: 1100,
      aerobic_decay: null,
      cp_se: 3,
      w_prime_se: 400,
      r2: 0.99,
      see: 4,
      efforts: [],
      curve: [],
      warnings: [],
    },
  };
}

function makeHarness(initialTab: Tab = "activities") {
  const stores = {
    tab: writable<Tab>(initialTab),
    selectedPages: writable<Record<string, string>>({}),
    selectedActivity: writable<number | null>(null),
    selectedSegment: writable<number | null>(null),
    rangeChoice: writable<RangeChoice>(rolling("6w")),
    activeOverlay: writable<OverlayState>(null),
  };
  const nav = createNavigationController(stores);
  const stop = nav.start();
  const flush = async () => {
    await Promise.resolve();
    nav.flush();
  };
  return { stores, nav, stop, flush };
}

describe("navigation history", () => {
  it("traverses Overview -> CP Gantt -> CP Fit -> Back -> Forward", async () => {
    const { stores, nav, stop, flush } = makeHarness("overview");
    const fitA = makeFit(11, 295);
    const fitB = makeFit(12, 310);

    stores.selectedPages.set({ overview: "summary" });
    await flush();
    expect(get(nav.canGoBack)).toBe(false);

    // Open CP Gantt timeline
    nav.openOverlay({ kind: "cp-timeline", sport: "bike" });
    await flush();
    expect(get(nav.canGoBack)).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-timeline", sport: "bike" });

    // Click a CP fit bar to inspect it
    nav.openOverlay({ kind: "cp-fit", fit: fitA });
    await flush();
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-fit", fit: fitA });

    // Back -> returns to CP Gantt timeline
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-timeline", sport: "bike" });
    expect(get(nav.canGoForward)).toBe(true);

    // Forward -> returns to Fit A
    expect(nav.goForward()).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-fit", fit: fitA });

    // Open Fit B from Previous Fits, then step all the way back to Overview
    nav.openOverlay({ kind: "cp-fit", fit: fitB });
    await flush();
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-fit", fit: fitA });
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-timeline", sport: "bike" });
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toBeNull();
    expect(get(stores.tab)).toBe("overview");
    expect(get(nav.canGoBack)).toBe(false);

    stop();
  });

  it("traverses activity plots <-> overview and batches openActivity into one step", async () => {
    const { stores, nav, stop, flush } = makeHarness("activities");

    // Initial async auto-selections replace the initial blank slot instead of pushing.
    stores.selectedActivity.set(10);
    stores.selectedPages.set({ activities: "plots" });
    await flush();
    expect(get(nav.canGoBack)).toBe(false);

    // Switch to Overview and change range to 12m
    stores.tab.set("overview");
    await flush();
    stores.selectedPages.set({ activities: "plots", overview: "summary" });
    await flush();
    stores.rangeChoice.set(rolling("12m"));
    await flush();

    // Jump from Overview chart into Activity 42 (sets selectedActivity + tab in one tick)
    stores.selectedActivity.set(42);
    stores.tab.set("activities");
    await flush();

    // Back once -> Overview (12m), NOT a bogus intermediate entry
    expect(nav.goBack()).toBe(true);
    expect(get(stores.tab)).toBe("overview");
    const r12 = get(stores.rangeChoice);
    expect(r12.type === "rolling" ? r12.key : null).toBe("12m");

    // Back again -> Overview (6w)
    expect(nav.goBack()).toBe(true);
    expect(get(stores.tab)).toBe("overview");
    const r6 = get(stores.rangeChoice);
    expect(r6.type === "rolling" ? r6.key : null).toBe("6w");

    // Back again -> Activities (activity 10, Plots page)
    expect(nav.goBack()).toBe(true);
    expect(get(stores.tab)).toBe("activities");
    expect(get(stores.selectedActivity)).toBe(10);
    expect(get(stores.selectedPages).activities).toBe("plots");

    // Forward three times -> back to Activity 42
    expect(nav.goForward()).toBe(true);
    expect(nav.goForward()).toBe(true);
    expect(nav.goForward()).toBe(true);
    expect(get(stores.tab)).toBe("activities");
    expect(get(stores.selectedActivity)).toBe(42);
    expect(get(nav.canGoForward)).toBe(false);

    stop();
  });

  it("records page switches within the same tab and truncates forward stack on new navigation", async () => {
    const { stores, nav, stop, flush } = makeHarness("activities");
    stores.selectedActivity.set(1);
    stores.selectedPages.set({ activities: "summary" });
    await flush();

    stores.selectedPages.set({ activities: "plots" });
    await flush();
    stores.selectedPages.set({ activities: "laps" });
    await flush();

    expect(nav.goBack()).toBe(true);
    expect(get(stores.selectedPages).activities).toBe("plots");
    expect(get(nav.canGoForward)).toBe(true);

    // Navigating somewhere new clears the forward stack
    stores.tab.set("calendar");
    await flush();
    expect(get(nav.canGoForward)).toBe(false);
    expect(nav.goForward()).toBe(false);

    expect(nav.goBack()).toBe(true);
    expect(get(stores.tab)).toBe("activities");
    expect(get(stores.selectedPages).activities).toBe("plots");

    stop();
  });

  it("closes an active overlay on tab switch and restores it on back", async () => {
    const { stores, nav, stop, flush } = makeHarness("overview");
    nav.openOverlay({ kind: "cp-timeline", sport: "run" });
    await flush();

    // Switching tabs dismisses the overlay automatically
    stores.tab.set("athlete");
    await flush();
    expect(get(stores.activeOverlay)).toBeNull();
    expect(get(stores.tab)).toBe("athlete");

    // Back reopens the overlay on Overview
    expect(nav.goBack()).toBe(true);
    expect(get(stores.tab)).toBe("overview");
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-timeline", sport: "run" });

    stop();
  });

  it("replaces sport in CP timeline without adding a redundant back step", async () => {
    const { stores, nav, stop, flush } = makeHarness("overview");
    const runFit = makeFit(21, 320);

    nav.openOverlay({ kind: "cp-timeline", sport: "bike" });
    await flush();
    nav.replaceOverlay({ kind: "cp-timeline", sport: "run" });
    await flush();

    nav.openOverlay({ kind: "cp-fit", fit: runFit });
    await flush();

    // Back returns to run timeline
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-timeline", sport: "run" });

    // Back once more returns straight to Overview (skipping bike)
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toBeNull();
    expect(get(nav.canGoBack)).toBe(false);

    stop();
  });

  it("commits overlay transitions synchronously and exposes back/forward labels", () => {
    const { stores, nav, stop } = makeHarness("activities");
    const fitA = makeFit(31, 305);

    // Switch to Overview (queued on microtask) then immediately open CP timeline
    // in the same tick: Overview must be flushed before pushing CP timeline.
    stores.tab.set("overview");
    nav.openOverlay({ kind: "cp-timeline", sport: "bike" });
    expect(get(nav.backLabel)).toBe("Overview (Last 6 weeks)");
    expect(get(nav.forwardLabel)).toBeNull();

    // Open a CP fit synchronously (no microtask flush needed)
    nav.openOverlay({ kind: "cp-fit", fit: fitA });
    expect(get(nav.backLabel)).toBe("CP timeline");

    // Back goes to CP timeline, Forward points to CP fit (305 W)
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toEqual({ kind: "cp-timeline", sport: "bike" });
    expect(get(nav.backLabel)).toBe("Overview (Last 6 weeks)");
    expect(get(nav.forwardLabel)).toBe("CP fit (305 W)");

    // Back again closes popup to Overview (not straight to Activities)
    expect(nav.goBack()).toBe(true);
    expect(get(stores.activeOverlay)).toBeNull();
    expect(get(stores.tab)).toBe("overview");
    expect(get(nav.backLabel)).toBe("Activities");

    stop();
  });

  it("caps history length at MAX_HISTORY", async () => {
    const { stores, nav, stop, flush } = makeHarness("activities");
    stores.selectedActivity.set(1);
    await flush();

    for (let i = 2; i <= MAX_HISTORY + 25; i++) {
      stores.selectedActivity.set(i);
      await flush();
    }

    expect(get(nav.state).entries.length).toBe(MAX_HISTORY);
    expect(get(nav.state).index).toBe(MAX_HISTORY - 1);
    stop();
  });

  it("binds Cmd+[/] and Ctrl+[/] to nav-back and nav-forward", () => {
    expect(actionFor(DEFAULT_BINDINGS, "Cmd+BracketLeft")).toBe("nav-back");
    expect(actionFor(DEFAULT_BINDINGS, "Ctrl+BracketLeft")).toBe("nav-back");
    expect(actionFor(DEFAULT_BINDINGS, "Cmd+BracketRight")).toBe("nav-forward");
    expect(actionFor(DEFAULT_BINDINGS, "Ctrl+BracketRight")).toBe("nav-forward");

    const calls: string[] = [];
    const off = onActions({
      "nav-back": () => calls.push("back"),
      "nav-forward": () => calls.push("forward"),
    });

    const backEvt = new KeyboardEvent("keydown", { code: "BracketLeft", key: "[", metaKey: true, cancelable: true });
    handleKey(backEvt);
    expect(backEvt.defaultPrevented).toBe(true);

    const fwdEvt = new KeyboardEvent("keydown", { code: "BracketRight", key: "]", metaKey: true, cancelable: true });
    handleKey(fwdEvt);
    expect(fwdEvt.defaultPrevented).toBe(true);

    expect(calls).toEqual(["back", "forward"]);
    off();
  });
});
