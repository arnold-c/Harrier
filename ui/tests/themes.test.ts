import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import { appearance, currentTheme, deleteTheme, saveTheme, setAppearance, startAppearance } from "../src/lib/appearance";
import { DEFAULT_CHANNEL_COLOURS, streamColour } from "../src/charts/util";
import { paletteVersion } from "../src/lib/palette";
import { followThemeStreams } from "../src/lib/theme-streams";
import {
  BUILTIN_THEMES,
  DEFAULT_APPEARANCE,
  THEME_COLOURS,
  activeTheme,
  copyTheme,
  parseAppearance,
  parseTheme,
  parseThemes,
  themeColours,
  themeDeclarations,
  themeStreams,
  withRgb,
} from "../src/lib/themes";
import type { ColourTheme } from "../src/lib/themes";

const sepia = BUILTIN_THEMES.find((t) => t.id === "sepia")!;
const mine: ColourTheme = { id: "mine", name: "Mine", scheme: "light", colours: { bg: "#eeeeee" } };

describe("colour themes", () => {
  it("built-in themes set every colour", () => {
    for (const t of BUILTIN_THEMES) expect(Object.keys(t.colours).sort()).toEqual(THEME_COLOURS.map((c) => c.key).sort());
  });

  it("the default light theme is sepia, not white", () => {
    expect(DEFAULT_APPEARANCE.light).toBe("sepia");
    expect(sepia.colours.bg).not.toBe("#ffffff");
    expect(sepia.colours.panel).not.toBe("#ffffff");
  });

  it("user themes take missing colours from the built-in theme of their scheme", () => {
    const c = themeColours(mine);
    expect(c.bg).toBe("#eeeeee");
    expect(c.fg).toBe(sepia.colours.fg);
  });

  it("chooses the theme for the system's scheme, or the fixed one", () => {
    const system = { ...DEFAULT_APPEARANCE, mode: "system" } as const;
    expect(activeTheme(system, [], false).id).toBe("sepia");
    expect(activeTheme(system, [], true).id).toBe("dark");
    expect(activeTheme({ ...DEFAULT_APPEARANCE, mode: "light" }, [], true).id).toBe("sepia");
    expect(activeTheme({ ...DEFAULT_APPEARANCE, light: "mine" }, [mine], false).id).toBe("mine");
    // A deleted theme falls back to the built-in one.
    expect(activeTheme({ ...DEFAULT_APPEARANCE, light: "gone" }, [], false).id).toBe("sepia");
  });

  it("declares every colour variable and the colour scheme", () => {
    const decl = Object.fromEntries(themeDeclarations(mine));
    expect(decl["--bg"]).toBe("#eeeeee");
    expect(decl["--accent"]).toBe(sepia.colours.accent);
    expect(decl["color-scheme"]).toBe("light");
  });

  it("parses themes, keeping only known, valid colours", () => {
    const t = parseTheme({ id: "x", name: " X ", scheme: "dark", colours: { bg: "#000", fg: "nonsense", wat: "#fff" } });
    expect(t).toEqual({ id: "x", name: "X", scheme: "dark", colours: { bg: "#000" }, streams: {} });
    const s = parseTheme({ ...mine, streams: { hr: "#112233", power: "red", "": "#000000" } });
    expect(s?.streams).toEqual({ hr: "#112233" });
    expect(parseTheme({ id: "x", name: "X", scheme: "sepia", colours: {} })).toBeNull();
    expect(parseTheme("x")).toBeNull();
    expect(parseThemes([mine, { ...mine, id: "sepia" }, null]).map((t) => t.id)).toEqual(["mine"]);
  });

  it("parses appearance with defaults", () => {
    expect(parseAppearance(null)).toEqual(DEFAULT_APPEARANCE);
    expect(parseAppearance({ mode: "dark", light: "mine" })).toEqual({ mode: "dark", light: "mine", dark: "dark" });
  });

  it("copies every colour of a theme", () => {
    const copy = copyTheme(sepia, "Copy", "c");
    expect(copy).toMatchObject({ id: "c", name: "Copy", scheme: "light" });
    expect(copy.colours).toEqual(sepia.colours);
    expect(copyTheme({ ...mine, streams: { hr: "#112233" } }, "Copy", "c").streams).toEqual({ hr: "#112233" });
  });

  it("built-in themes keep every stream's usual colour", () => {
    for (const t of BUILTIN_THEMES) expect(themeStreams(t)).toEqual({});
    expect(themeStreams(mine)).toEqual({});
  });

  it("keeps a colour's opacity when a picker sets its hue", () => {
    expect(withRgb("rgba(0, 0, 0, 0.5)", "#ff0000")).toBe("rgba(255, 0, 0, 0.5)");
    expect(withRgb("#000000", "#ff0000")).toBe("#ff0000");
  });
});

describe("appearance", () => {
  it("applies the current theme and falls back when a theme in use is deleted", async () => {
    startAppearance();
    await setAppearance({ mode: "light", light: "sepia", dark: "dark" });
    expect(document.documentElement.style.getPropertyValue("--bg")).toBe(sepia.colours.bg);
    await saveTheme(mine);
    await setAppearance({ ...get(appearance), light: "mine" });
    expect(document.documentElement.style.getPropertyValue("--bg")).toBe("#eeeeee");
    expect(document.documentElement.style.getPropertyValue("color-scheme")).toBe("light");
    await deleteTheme("mine");
    expect(get(appearance).light).toBe("sepia");
    expect(get(currentTheme).id).toBe("sepia");
  });

  it("colours streams with the current theme, redrawing charts only when they change", async () => {
    await setAppearance({ mode: "light", light: "sepia", dark: "dark" });
    const stop = followThemeStreams();
    expect(streamColour("hr")).toBe(DEFAULT_CHANNEL_COLOURS.hr);
    const before = get(paletteVersion);
    await saveTheme({ ...mine, streams: { hr: "#112233" } });
    await setAppearance({ ...get(appearance), light: "mine" });
    expect(streamColour("hr")).toBe("#112233");
    const after = get(paletteVersion);
    expect(after).toBeGreaterThan(before);
    await saveTheme({ ...mine, colours: { bg: "#dddddd" }, streams: { hr: "#112233" } });
    expect(get(paletteVersion)).toBe(after);
    await deleteTheme("mine");
    expect(streamColour("hr")).toBe(DEFAULT_CHANNEL_COLOURS.hr);
    stop();
  });
});
