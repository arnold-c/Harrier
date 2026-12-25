import { describe, expect, it } from "vitest";
import { SETTINGS_GROUPS, SETTINGS_TABS, reopenSettingsAfterReload, settingsToReopen } from "../src/app/settings";

function memoryStorage(): Pick<Storage, "getItem" | "setItem" | "removeItem"> {
  const items = new Map<string, string>();
  return {
    getItem: (k) => items.get(k) ?? null,
    setItem: (k, v) => void items.set(k, v),
    removeItem: (k) => void items.delete(k),
  };
}

describe("settings tabs", () => {
  it("come shared first, then the athlete's", () => {
    const groups = SETTINGS_TABS.map((t) => t.group);
    expect(groups.indexOf("athlete")).toBeGreaterThan(groups.lastIndexOf("shared"));
    expect(SETTINGS_GROUPS.map((g) => g.id)).toEqual(["shared", "athlete"]);
    expect(SETTINGS_TABS.filter((t) => t.group === "athlete")[0].id).toBe("profile");
  });

  it("have labels unique across groups, so a path names one", () => {
    const labels = SETTINGS_TABS.map((t) => t.label);
    expect(new Set(labels).size).toBe(labels.length);
  });

  it("reopen once after a reload, on the tab they were left on", () => {
    const storage = memoryStorage();
    expect(settingsToReopen(storage)).toBeNull();
    reopenSettingsAfterReload("equipment", storage);
    expect(settingsToReopen(storage)).toBe("equipment");
    expect(settingsToReopen(storage)).toBeNull();
  });

  it("ignore a kept tab that is no longer one", () => {
    const storage = memoryStorage();
    storage.setItem("harrier-reopen-settings", "athlete-import");
    expect(settingsToReopen(storage)).toBeNull();
  });
});
