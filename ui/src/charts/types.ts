// The chart contract. Built-in charts implement the same interface as
// plugins, so user charts are first-class: a chart declares data requests,
// the host resolves them in one batch, then mounts or updates the chart.

import type { Readable, Writable } from "svelte/store";
import type { ReplayClock } from "../lib/clock";
import type { EffortChoice } from "../lib/efforts";
import type { ActivityDetail, ActivityPatch, DataRequest, RangeStats, Sport, TestInterval, XAxis } from "../api/bindings";
import type { DecodedResult } from "../api/raw";
import type { Units } from "../lib/format";
import type { UnitsFor } from "../lib/units";
import type { ThresholdProposal } from "../lib/thresholds";

export type { DecodedResult as DataResult } from "../api/raw";

/** The subset of JSON Schema that drives chart settings forms. */
export type JSONSchema = {
  type?: "object" | "string" | "number" | "integer" | "boolean" | "array";
  title?: string;
  description?: string;
  enum?: (string | number)[];
  enumTitles?: string[];
  default?: unknown;
  minimum?: number;
  maximum?: number;
  /** Values offered as suggestions for a number setting, which still takes any. */
  examples?: number[];
  items?: JSONSchema;
  properties?: Record<string, JSONSchema>;
  /**
   * Hint for the form: offer the metric list, exercise list, channels, an
   * activity plot's panels, any number of the activity's streams, a
   * colour (automatic, picked, or by a stream), or colours of the streams
   * the setting with format `channel-groups` shows (by stream key).
   */
  format?: "metric" | "exercise" | "channel" | "channel-groups" | "streams" | "colour" | "stream-colours";
  /**
   * Built-in charts only (not JSON): whether the form shows this setting
   * for the chart's current settings, defaults included. Shown when unset.
   */
  visible?: (config: Record<string, unknown>) => boolean;
};

export type Theme = "light" | "dark";

/** The activity a chart on an activity page shows. */
export type ActivityInfo = { id: number; sport: Sport; date: string; sub_sport?: string | null; custom_sport?: string | null };

/** A stretch of an activity in seconds after its start, such as a lap. */
export type SecondsRange = { start_s: number; end_s: number };

/**
 * A lap, part, test interval or segment effort chosen in a list. `key`
 * names it alike in every list: "lap:<idx>", "part:<idx>", "test:<id>",
 * "seg:<effort id>".
 */
export type ChosenRange = SecondsRange & { key: string; label: string };

/** The segment a chart on a segment page shows. */
export type SegmentScope = { id: number; sport: Sport; sub_sport?: string | null };

/** Writes only built-in charts may perform; plugins never get these. */
export interface HostActions {
  detail: Readable<ActivityDetail | null>;
  updateActivity(patch: ActivityPatch): Promise<void>;
  addTestIntervalRange(startS: number, endS: number): Promise<TestInterval>;
  addTestIntervalLap(lap: number): Promise<TestInterval>;
  deleteTestInterval(id: number): Promise<void>;
  /** Workout codes in use, most used first, for suggestions. */
  workoutCodes(): Promise<string[]>;
  /** Offers thresholds measured on the activity for saving. */
  proposeThresholds(p: ThresholdProposal): void;
  /** The numbers of a stretch of the activity, in seconds after its start. */
  rangeStats(startS: number, endS: number): Promise<RangeStats>;
}

export interface ChartContext {
  /** Units for the page's activity or segment, or the general units elsewhere. */
  units: Units;
  /**
   * Units for a sport and sub-sport, with the user's overrides; the general
   * units without a sport. For charts spanning several sports.
   */
  unitsFor: UnitsFor;
  theme: Theme;
  /** Shared x axis mode of activity plots, when the chart was asked for data. */
  xAxis: XAxis;
  /** Hover position in x-axis units, shared across charts. */
  hover: Readable<number | null>;
  selection: Readable<[number, number] | null>;
  setHover(x: number | null): void;
  setSelection(range: [number, number] | null): void;
  setXAxis(mode: XAxis): void;
  /**
   * Range the activity plots zoom to, in x-axis units; null shows all.
   * Built-in charts only, for now.
   */
  zoom?: Readable<[number, number] | null>;
  /**
   * Extra hover positions in x-axis units, such as every time the route
   * passes the map's cursor. Built-in charts only, for now.
   */
  hoverMarks?: Readable<number[]>;
  setHoverMarks?(xs: number[]): void;
  /**
   * The lap, part or segment effort the pointer is over in a list, in
   * seconds after the start, for the plots and map to light up. Built-in
   * charts only, for now.
   */
  hoverRange?: Readable<SecondsRange | null>;
  setHoverRange?(range: SecondsRange | null): void;
  /**
   * The laps and segments chosen in any list, shared by every page of the
   * activity. Built-in charts only, for now.
   */
  chosen?: Readable<ChosenRange[]>;
  /**
   * Chooses laps or segments: selects `range` (their span in x-axis units)
   * and zooms the plots to it; no items clears the selection and the zoom.
   * `setSelection` (a range of one's own) unchooses them.
   */
  choose?(items: ChosenRange[], range: [number, number] | null): void;
  setZoom?(range: [number, number] | null): void;
  openActivity(id: number): void;
  /** Set on activity pages. */
  activity: ActivityInfo | null;
  /** Set on segment pages. */
  segment?: SegmentScope | null;
  /**
   * Which of the segment's efforts are shown and ticked, shared by the
   * segment charts. Built-in charts only.
   */
  effortChoice?: Writable<EffortChoice>;
  /** The page's replay clock, shared by the tiles showing a replay. Built-in charts only. */
  replay?: ReplayClock;
  /** Set on overview pages: the selected season or rolling range. */
  range: { from: string; to: string } | null;
  season: number | null;
  /** Extra data requests (zoomed windows, drill-downs). Read-only. */
  fetch(requests: DataRequest[]): Promise<DecodedResult[]>;
  /** Present for built-in charts only. */
  actions?: HostActions;
  /**
   * Keeps new settings for the chart's own tile, as its settings form
   * would, such as columns chosen from a table's right-click menu. Set
   * for built-in charts on pages; the tile then updates with them.
   */
  saveConfig?(config: Record<string, unknown>): void;
}

export interface ChartInstance<C> {
  update(data: DecodedResult[], config: C): void;
  resize(width: number, height: number): void;
  destroy(): void;
}

export interface ChartType<C> {
  /** "activity-series", "pmc", "plugin:me.hrv-trend" */
  id: string;
  name: string;
  /** "both" is activity and overview pages; "segment" is segment pages only. */
  scope: "activity" | "overview" | "both" | "segment";
  configSchema: JSONSchema;
  defaultConfig: C;
  requests(config: C, ctx: ChartContext): DataRequest[];
  mount(el: HTMLElement, data: DecodedResult[], config: C, ctx: ChartContext): ChartInstance<C>;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type AnyChart = ChartType<any>;
