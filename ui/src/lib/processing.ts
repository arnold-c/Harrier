// Processing rules as the settings edit them: what each rule applies to,
// and its settings, unset ones inherited from the rules under it.

import type { FixMode, ProcessingOptions, ProcessingParams, ProcessingRule, SmoothMethod, Sport, StreamChannel } from "../api/bindings";

/** The streams rules can name; latitude stands for the position. */
export const RULE_STREAMS: readonly StreamChannel[] = ["hr", "speed", "power", "cadence", "alt", "distance", "temp", "lat"];

export const RULE_STREAM_LABELS: Readonly<Partial<Record<StreamChannel, string>>> = {
  hr: "Heart rate",
  speed: "Speed",
  power: "Power",
  cadence: "Cadence",
  alt: "Altitude",
  distance: "Distance",
  temp: "Temperature",
  lat: "Position",
};

export const SMOOTH_LABELS: Readonly<Record<SmoothMethod, string>> = {
  none: "None",
  mean: "Mean",
  median: "Median",
  ewma: "Two-way EWMA",
};

export const FIX_LABELS: Readonly<Record<FixMode, string>> = {
  flag: "Flag for review",
  fill: "Fill in",
};

/** The defaults a rule's unset settings come to when nothing sets them. */
export const DEFAULTS = { detect: true, sensitivity: 4, fix: "flag" as FixMode, smoothing: { method: "none" as SmoothMethod, window_s: 0 } };

/** Settings with unset fields left out, as saved. */
export function cleanParams(p: ProcessingParams): ProcessingParams {
  const out: ProcessingParams = {};
  if (p.detect != null) out.detect = p.detect;
  if (p.sensitivity != null && Number.isFinite(p.sensitivity)) out.sensitivity = p.sensitivity;
  if (p.fix != null) out.fix = p.fix;
  if (p.smoothing != null) out.smoothing = p.smoothing;
  return out;
}

/** Options with every rule's settings cleaned and empty rules dropped. */
export function cleanOptions(o: ProcessingOptions): ProcessingOptions {
  return {
    global: cleanParams(o.global ?? {}),
    rules: (o.rules ?? [])
      .filter((r) => r.sport !== null || r.channel !== null)
      .map((r) => ({ ...r, sub_sport: r.sport && r.sub_sport?.trim() ? r.sub_sport.trim() : null, params: cleanParams(r.params) })),
  };
}

/** What a rule applies to, in words: "Run (treadmill) · Speed". */
export function ruleScope(r: ProcessingRule, sportLabel: (s: Sport) => string): string {
  const sport = r.sport ? `${sportLabel(r.sport)}${r.sub_sport ? ` (${r.sub_sport})` : ""}` : null;
  const stream = r.channel ? (RULE_STREAM_LABELS[r.channel] ?? r.channel) : null;
  return [sport, stream].filter(Boolean).join(" · ") || "Nothing chosen";
}

/** A new rule for a stream on every sport. */
export function newRule(): ProcessingRule {
  return { sport: null, sub_sport: null, channel: "hr", params: {} };
}
