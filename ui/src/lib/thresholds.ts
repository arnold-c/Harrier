// Threshold kinds with their display units and input conversion.

import type { ThresholdKind } from "../api/bindings";
import type { Units } from "./format";

export const THRESHOLD_KINDS: { kind: ThresholdKind; label: string }[] = [
  { kind: "ftp", label: "FTP" },
  { kind: "cp", label: "Critical power" },
  { kind: "w_prime", label: "W′" },
  { kind: "lthr", label: "LTHR" },
  { kind: "max_hr", label: "Max HR" },
  { kind: "rest_hr", label: "Resting HR" },
  { kind: "threshold_pace", label: "Threshold pace" },
];

/** The unit a threshold is typed in. */
export function inputUnit(kind: ThresholdKind, units: Units): string {
  switch (kind) {
    case "ftp":
    case "cp":
      return "W";
    case "w_prime":
      return "kJ";
    case "threshold_pace":
      return units === "imperial" ? "min/mi" : "min/km";
    default:
      return "bpm";
  }
}

const METRES = { metric: 1000, imperial: 1609.344 };

/** Stored value (W, J, bpm, m/s) as typed text. */
export function toInput(kind: ThresholdKind, value: number, units: Units): string {
  if (kind === "w_prime") return (value / 1000).toFixed(1);
  if (kind === "threshold_pace") {
    const secs = METRES[units] / value;
    return `${Math.floor(secs / 60)}:${String(Math.round(secs % 60)).padStart(2, "0")}`;
  }
  return String(Math.round(value));
}

/** Typed text to the stored value; `null` when it cannot be read. */
export function fromInput(kind: ThresholdKind, text: string, units: Units): number | null {
  const t = text.trim();
  if (kind === "threshold_pace") {
    const m = /^(\d+):(\d{1,2})$/.exec(t);
    const secs = m ? Number(m[1]) * 60 + Number(m[2]) : Number(t) * 60;
    return Number.isFinite(secs) && secs > 0 ? METRES[units] / secs : null;
  }
  const v = Number(t.replace(",", "."));
  if (!Number.isFinite(v) || v <= 0) return null;
  return kind === "w_prime" ? v * 1000 : v;
}
