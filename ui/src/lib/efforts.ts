// Choosing and labelling segment efforts, shared by the Segments tab and
// the map's segment panel.

import * as d3 from "d3";
import type { SegmentEffort } from "../api/bindings";

/** Inclusive local dates and a count of fastest efforts; null fields do not filter. */
export type EffortFilter = { from: string | null; to: string | null; top: number | null };

export const NO_FILTER: EffortFilter = { from: null, to: null, top: null };

/** The filter, and the ids of efforts unticked within it. */
export type EffortChoice = { filter: EffortFilter; dropped: number[] };

export const NO_CHOICE: EffortChoice = { filter: NO_FILTER, dropped: [] };

/** The efforts shown by a choice, fastest first, and those ticked. */
export function chooseEfforts(efforts: SegmentEffort[], c: EffortChoice): { shown: SegmentEffort[]; ticked: SegmentEffort[] } {
  const shown = filterEfforts(efforts, c.filter);
  return { shown, ticked: shown.filter((e) => !c.dropped.includes(e.id ?? -1)) };
}

/** Efforts within the dates, fastest first, cut to the fastest `top`. */
export function filterEfforts(efforts: SegmentEffort[], f: EffortFilter): SegmentEffort[] {
  const inRange = efforts.filter((e) => (!f.from || (e.date ?? "") >= f.from) && (!f.to || (e.date ?? "") <= f.to));
  const fastest = [...inRange].sort((a, b) => a.elapsed_s - b.elapsed_s);
  return f.top && f.top > 0 ? fastest.slice(0, f.top) : fastest;
}

/** A colour per effort, stable for its position in a list. */
export function effortColour(i: number): string {
  return d3.schemeTableau10[i % d3.schemeTableau10.length];
}

export function effortLabel(e: SegmentEffort): string {
  return [e.date, e.activity_name].filter(Boolean).join(" · ");
}
