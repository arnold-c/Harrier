// Colour themes: named sets of values for the app's colour variables.
// Built-in themes cover every colour; a user theme may leave some out and
// takes them from the built-in theme of its scheme, so themes saved before a
// colour was added still work. Which theme shows is chosen by appearance
// preferences: a theme for light mode, one for dark mode, and whether to
// follow the system or always use one of them. A theme also colours data
// streams; streams it leaves out keep their usual colours.

import * as d3 from "d3";
import { parseStreamColours } from "./stream-colours";

export type Scheme = "light" | "dark";

/** The colour variables a theme sets, with what each colours. */
export const THEME_COLOURS = [
  { key: "bg", label: "Background" },
  { key: "panel", label: "Panels" },
  { key: "panel-2", label: "Buttons and headers" },
  { key: "fg", label: "Text" },
  { key: "muted", label: "Secondary text" },
  { key: "border", label: "Borders and axes" },
  { key: "accent", label: "Accent" },
  { key: "accent-fg", label: "Text on accent" },
  { key: "danger", label: "Danger" },
  { key: "ok", label: "Success" },
  { key: "grid", label: "Chart grid" },
  { key: "hover-line", label: "Chart crosshair" },
  { key: "selection", label: "Selection" },
  { key: "ctl", label: "Fitness (CTL)" },
  { key: "atl", label: "Fatigue (ATL)" },
  { key: "tsb", label: "Form (TSB)" },
] as const;

export type ColourKey = (typeof THEME_COLOURS)[number]["key"];
export type Colours = Record<ColourKey, string>;

export type ColourTheme = {
  id: string;
  name: string;
  scheme: Scheme;
  colours: Partial<Colours>;
  /** Colours of data streams, by stream key; others keep their usual colours. */
  streams?: Record<string, string>;
};

/** Which themes show: one per scheme, and the scheme to use. */
export type Appearance = {
  mode: "system" | Scheme;
  light: string;
  dark: string;
};

/** Load colours shared by the built-in themes. */
const LOAD = { ctl: "#2f6fb0", atl: "#d1495b", tsb: "#edae49" };

/** Warm paper: cream surfaces, sepia text and borders, the usual accents. */
const SEPIA: Colours = {
  bg: "#ede2d9",
  panel: "#f0e8e0",
  "panel-2": "#fbecdc",
  fg: "#2b2620",
  muted: "#6b6156",
  border: "#d8cfbf",
  accent: "#2f6fb0",
  "accent-fg": "#fdfaf3",
  danger: "#b03a2e",
  ok: "#3d7a4f",
  grid: "rgba(70, 50, 25, 0.09)",
  "hover-line": "rgba(43, 38, 32, 0.55)",
  selection: "rgba(47, 111, 176, 0.15)",
  ...LOAD,
};

const DARK: Colours = {
  bg: "#1c1c1e",
  panel: "#242426",
  "panel-2": "#2c2c2e",
  fg: "#f2f2f7",
  muted: "#98989f",
  border: "#3a3a3c",
  accent: "#5aa0e6",
  "accent-fg": "#ffffff",
  danger: "#c0392b",
  ok: "#2e8b57",
  grid: "rgba(255, 255, 255, 0.08)",
  "hover-line": "rgba(255, 255, 255, 0.6)",
  selection: "rgba(164, 194, 238, 0.2)",
  ...LOAD,
};

// Both built-in themes keep every stream's usual colour.
export const BUILTIN_THEMES: readonly ColourTheme[] = [
  { id: "sepia", name: "Sepia", scheme: "light", colours: SEPIA, streams: {} },
  { id: "dark", name: "Dark", scheme: "dark", colours: DARK, streams: {} },
];

export const DEFAULT_APPEARANCE: Appearance = { mode: "light", light: "sepia", dark: "dark" };

const BASE: Record<Scheme, Colours> = { light: SEPIA, dark: DARK };

export function isBuiltin(id: string): boolean {
  return BUILTIN_THEMES.some((t) => t.id === id);
}

/** Every colour of `theme`, missing ones from its scheme's built-in theme. */
export function themeColours(theme: ColourTheme): Colours {
  return { ...BASE[theme.scheme], ...theme.colours };
}

/** The stream colours `theme` sets. */
export function themeStreams(theme: ColourTheme): Record<string, string> {
  return theme.streams ?? {};
}

/** The built-in themes, then the user's. */
export function allThemes(user: readonly ColourTheme[]): ColourTheme[] {
  return [...BUILTIN_THEMES, ...user];
}

/** The theme to show, given whether the system is in dark mode. */
export function activeTheme(appearance: Appearance, user: readonly ColourTheme[], systemDark: boolean): ColourTheme {
  const scheme: Scheme = appearance.mode === "system" ? (systemDark ? "dark" : "light") : appearance.mode;
  const id = appearance[scheme];
  return allThemes(user).find((t) => t.id === id) ?? BUILTIN_THEMES.find((t) => t.scheme === scheme)!;
}

/** CSS declarations for `:root`, including `color-scheme` so native controls match. */
export function themeDeclarations(theme: ColourTheme): [string, string][] {
  const colours = themeColours(theme);
  return [...THEME_COLOURS.map(({ key }): [string, string] => [`--${key}`, colours[key]]), ["color-scheme", theme.scheme]];
}

export function isColour(v: unknown): v is string {
  return typeof v === "string" && v.trim() !== "" && d3.color(v) !== null;
}

const isScheme = (v: unknown): v is Scheme => v === "light" || v === "dark";
const COLOUR_KEYS = new Set<string>(THEME_COLOURS.map((c) => c.key));

/** A theme from stored or pasted JSON, keeping only known, valid colours and stream colours; null when it is not one. */
export function parseTheme(raw: unknown): ColourTheme | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  if (typeof r.id !== "string" || !r.id || typeof r.name !== "string" || !isScheme(r.scheme)) return null;
  const given = r.colours && typeof r.colours === "object" ? Object.entries(r.colours) : [];
  const colours = Object.fromEntries(given.filter(([k, v]) => COLOUR_KEYS.has(k) && isColour(v))) as Partial<Colours>;
  return { id: r.id, name: r.name.trim() || "Untitled", scheme: r.scheme, colours, streams: parseStreamColours(r.streams) };
}

/** User themes from storage, dropping invalid ones and any that reuse a built-in id. */
export function parseThemes(raw: unknown): ColourTheme[] {
  if (!Array.isArray(raw)) return [];
  return raw.map(parseTheme).filter((t): t is ColourTheme => t !== null && !isBuiltin(t.id));
}

export function parseAppearance(raw: unknown): Appearance {
  if (!raw || typeof raw !== "object") return DEFAULT_APPEARANCE;
  const r = raw as Record<string, unknown>;
  return {
    mode: r.mode === "light" || r.mode === "dark" ? r.mode : "system",
    light: typeof r.light === "string" ? r.light : DEFAULT_APPEARANCE.light,
    dark: typeof r.dark === "string" ? r.dark : DEFAULT_APPEARANCE.dark,
  };
}

/** A new user theme copying every colour and stream colour of `from`. */
export function copyTheme(from: ColourTheme, name: string, id: string): ColourTheme {
  return { id, name, scheme: from.scheme, colours: themeColours(from), streams: { ...themeStreams(from) } };
}

/** `colour` with the red, green and blue of `hex`, keeping its opacity (colour pickers have none). */
export function withRgb(colour: string, hex: string): string {
  const next = d3.color(hex);
  if (!next) return colour;
  next.opacity = d3.color(colour)?.opacity ?? 1;
  return next.opacity < 1 ? next.formatRgb() : next.formatHex();
}

/** `#rrggbb` for a colour input. */
export function toHex(colour: string): string {
  return d3.color(colour)?.formatHex() ?? "#000000";
}
