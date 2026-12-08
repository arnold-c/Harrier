// Types for Harrier chart scripts, for your editor's JavaScript language
// server. Harrier rewrites this file and harrier-data.d.ts when it starts;
// edit your scripts, not these.
//
// A chart script is a plain ES module whose default export is a `Chart`.
// It runs in a sandbox with d3 (v7) as a global, no network and no file
// access, and reads data only through data requests.
//
// Streams: harrier-streams.d.ts lists every channel and field in your
// library, with units, and stream names complete from it.
//
// Theme: charts use the app's colours and fonts. Axes from d3.axisBottom
// and friends look like the built-in charts' without extra styling, and
// the app's colours are CSS variables: --fg, --muted, --border, --grid,
// --accent, --panel, --bg, --hover-line, --selection. Use them in styles,
// e.g. .style("stroke", "var(--accent)"), or resolved, from h.theme(), for
// canvas drawing.

import type { DataRequest, DataResult, Series, Sport, XAxis } from "./harrier-data";
import type { Streams } from "./harrier-streams";

export type { DataRequest };

/**
 * A channel or field. Completes the streams in your library (listed with
 * units in harrier-streams.d.ts); other names are allowed too.
 */
export type StreamKey = keyof Streams | (string & {});

/** d3 v7, as a global. Install @types/d3 here and remove this line for its types. */
declare global {
  const d3: any;
}

/** A streams series with typed arrays; `NaN` in `y` marks a gap. */
export type DecodedSeries = Omit<Series, "x" | "y"> & { x: Float32Array; y: Float32Array };

/** A data request's result; stream arrays arrive as `Float32Array`s. */
export type Result =
  | Exclude<DataResult, { kind: "streams" }>
  | (Omit<Extract<DataResult, { kind: "streams" }>, "series"> & { series: DecodedSeries[] });

export interface Readable<T> {
  subscribe(fn: (value: T) => void): () => void;
}

/** Where the chart is shown, shared hover and selection, and extra reads. */
export interface Context {
  units: "metric" | "imperial";
  theme: "light" | "dark";
  /** The activity plots' x axis; hover and selection are in its units. */
  xAxis: XAxis;
  /** Set on activity pages. */
  activity: { id: number; sport: Sport; date: string } | null;
  /** Set on overview pages: the chosen range of dates. */
  range: { from: string; to: string } | null;
  season: number | null;
  hover: Readable<number | null>;
  selection: Readable<[number, number] | null>;
  setHover(x: number | null): void;
  setSelection(range: [number, number] | null): void;
  openActivity(id: number): void;
  /** More requests, such as a zoomed window. */
  fetch(requests: DataRequest[]): Promise<Result[]>;
}

export interface Size {
  width: number;
  height: number;
}

/** The app's colours and font, resolved. */
export interface Theme {
  bg: string;
  panel: string;
  fg: string;
  muted: string;
  border: string;
  grid: string;
  accent: string;
  hoverLine: string;
  selection: string;
  font: string;
}

export interface Frame extends Size {
  /** The d3 selection of the `<svg>`. */
  svg: any;
  /** A `<g>` inside the margins; draw here. `width` and `height` are its size. */
  g: any;
}

/** Helpers, the last argument of `data` and `draw`. */
export interface Helpers {
  /** A streams request for the activity. `every` keeps every second, so streams pair up. */
  streams(ctx: Context, keys: StreamKey[], opts?: { every?: boolean; window?: [number, number] | null }): DataRequest;
  /** One stream of a streams result. */
  series(result: Result | undefined, key: StreamKey): DecodedSeries | undefined;
  /** `[x, y]` pairs of two streams sampled together, gaps left out. */
  pair(result: Result | undefined, x: StreamKey, y: StreamKey): [number, number][];
  /** The element's size in pixels. */
  size(el: HTMLElement): Size;
  /** An `<svg>` filling `el`, with a `<g>` inside the margins. */
  frame(el: HTMLElement, margin?: Partial<{ top: number; right: number; bottom: number; left: number }>): Frame;
  /** Bottom and left axes for two scales, with optional labels. */
  axes(frame: Frame, x: any, y: any, labels?: { x?: string; y?: string }): void;
  /** A line through a series, broken at gaps. */
  line(frame: Frame, series: DecodedSeries, x: any, y: any, opts?: { colour?: string; width?: number }): void;
  /** A whole scatter plot of `[x, y]` points. */
  scatter(el: HTMLElement, points: [number, number][], opts?: { x?: string; y?: string; colour?: string; radius?: number }): void;
  /** A line in place of a chart. */
  message(el: HTMLElement, text: string): void;
  /** A stream's name for people: "hr" → "Heart rate", "stance_time" → "Stance time". */
  label(key: StreamKey): string;
  /** The colour the activity plots use for a stream. */
  colour(key: StreamKey): string;
  /** The app's colours and font, for drawing on a canvas. */
  theme(): Theme;
}

/** One field of the settings form, for settings a plain default cannot describe. */
export interface SettingSchema {
  title?: string;
  /** Offer these values only. */
  enum?: (string | number)[];
  enumTitles?: string[];
}

export interface Chart<S extends Record<string, unknown> = Record<string, unknown>> {
  name: string;
  /** Which pages offer the chart; "activity" when left out. */
  scope?: "activity" | "overview" | "both";
  /** Settings and their defaults: strings, numbers and booleans each get a field. */
  settings?: S;
  /** Titles and choices for settings. */
  schema?: { [K in keyof S]?: SettingSchema };
  /** The data to read; `draw` gets the results in the same order. */
  data?(ctx: Context, settings: S, h: Helpers): DataRequest[];
  /**
   * Draws into `el`, which is empty and fills the tile. Runs again after
   * every save, settings change and resize. May return a clean-up function.
   */
  draw(el: HTMLElement, data: Result[], ctx: Context, settings: S, h: Helpers): void | (() => void);
}
