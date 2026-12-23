// Finding files in the auto-import's ignore list: by the date, sport and
// sub-sport of the activity a file holds, why it is there, and its name.

import type { IgnoreReason, IgnoredFile, Sport } from "../api/bindings";
import { activityDate } from "./format";

/** What the list is narrowed to; empty fields do not narrow it. */
export type IgnoredFilter = {
  /** Inclusive local dates, `YYYY-MM-DD`. */
  from: string;
  to: string;
  sport: Sport | "";
  subSport: string;
  reason: IgnoreReason | "";
  /** Words that must all appear in the activity's or the file's name. */
  text: string;
};

export const NO_IGNORED_FILTER: IgnoredFilter = { from: "", to: "", sport: "", subSport: "", reason: "", text: "" };

/** A path's last part: its file name. */
export const fileName = (path: string | null) => path?.split(/[\\/]/).pop() ?? "";

/** The local date the file's activity started on, if known. */
export function ignoredDate(f: IgnoredFile): string | null {
  return f.activity ? activityDate(f.activity.start_utc, f.activity.tz_offset_s) : null;
}

function passes(f: IgnoredFile, q: IgnoredFilter): boolean {
  const date = ignoredDate(f);
  const a = f.activity ?? null;
  if ((q.from || q.to) && !date) return false;
  if (q.from && date! < q.from) return false;
  if (q.to && date! > q.to) return false;
  if (q.sport && a?.sport !== q.sport) return false;
  if (q.subSport && a?.sub_sport !== q.subSport) return false;
  if (q.reason && f.reason !== q.reason) return false;
  const words = q.text.toLowerCase().split(/\s+/).filter(Boolean);
  const hay = `${a?.name ?? ""} ${fileName(f.path)}`.toLowerCase();
  return words.every((w) => hay.includes(w));
}

/** The files `q` lets through, newest activity first; files whose activity is unknown last, most recently ignored first. */
export function filterIgnored(files: IgnoredFile[], q: IgnoredFilter): IgnoredFile[] {
  const start = (f: IgnoredFile) => (f.activity ? Date.parse(f.activity.start_utc) : -Infinity);
  return files
    .filter((f) => passes(f, q))
    .sort((a, b) => start(b) - start(a) || Date.parse(b.at) - Date.parse(a.at));
}

/** The sports the files' activities have, in order. */
export function ignoredSports(files: IgnoredFile[]): Sport[] {
  return [...new Set(files.flatMap((f) => (f.activity ? [f.activity.sport] : [])))].sort();
}

/** The sub-sports the files' activities of `sport` (any sport when empty) have, in order. */
export function ignoredSubSports(files: IgnoredFile[], sport: Sport | ""): string[] {
  const subs = files.flatMap((f) => (f.activity?.sub_sport && (!sport || f.activity.sport === sport) ? [f.activity.sub_sport] : []));
  return [...new Set(subs)].sort();
}
