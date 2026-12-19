import { get } from "svelte/store";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/api/client";
import type { CustomRangeDef } from "../src/state/context";
import { customRanges, parseCustomRanges, restoreCustomRanges, saveCustomRanges } from "../src/state/context";

const ninety: CustomRangeDef = { id: "cr-90", name: "Last 90d", kind: "rolling", days: 90 };
const spring: CustomRangeDef = { id: "cr-spring", name: "Spring", kind: "fixed", from: "2025-03-01", to: "2025-05-31" };

describe("custom ranges in the library's settings", () => {
  beforeEach(() => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    customRanges.set([]);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    customRanges.set([]);
    localStorage.clear();
  });

  it("keeps only well-formed ranges", () => {
    expect(parseCustomRanges([ninety, { id: "x", name: "bad", kind: "rolling" }, spring, 3])).toEqual([ninety, spring]);
    expect(parseCustomRanges({ not: "a list" })).toEqual([]);
  });

  it("saves them so a backup carries them", async () => {
    const set = vi.spyOn(api, "settingsSet").mockResolvedValue(null);
    await saveCustomRanges([ninety]);
    expect(get(customRanges)).toEqual([ninety]);
    expect(set).toHaveBeenCalledWith("overview_custom_ranges", [ninety]);
  });

  it("loads the library's ranges over the cached ones", async () => {
    customRanges.set([ninety]);
    vi.spyOn(api, "settingsGet").mockResolvedValue([spring]);
    const set = vi.spyOn(api, "settingsSet").mockResolvedValue(null);
    await restoreCustomRanges();
    expect(get(customRanges)).toEqual([spring]);
    expect(set).not.toHaveBeenCalled();
  });

  it("moves cached ranges into a library that has none", async () => {
    customRanges.set([ninety]);
    vi.spyOn(api, "settingsGet").mockResolvedValue(null);
    const set = vi.spyOn(api, "settingsSet").mockResolvedValue(null);
    await restoreCustomRanges();
    expect(get(customRanges)).toEqual([ninety]);
    expect(set).toHaveBeenCalledWith("overview_custom_ranges", [ninety]);
  });
});
