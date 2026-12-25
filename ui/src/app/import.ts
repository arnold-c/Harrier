// Import entry points: menu, button, drag-and-drop. All queue a job; the
// Jobs component shows progress and asks about likely duplicates.

import { api, errorMessage } from "../api/client";
import type { DuplicatePolicy, ImportReport } from "../api/client";
import { upload } from "../api/files";
import { askConfirm, notify } from "../lib/ask";
import { pickActivityFiles, pickFolder } from "../lib/dialog";
import { writable } from "svelte/store";

export const importError = writable<string | null>(null);

export async function importPaths(paths: string[], policy: DuplicatePolicy = "ask"): Promise<void> {
  if (paths.length === 0) return;
  try {
    await api.importFiles(paths, policy);
  } catch (e) {
    importError.set(errorMessage(e));
  }
}

/** Imports files dropped on a page served by harrier-server, uploading them first. */
export async function importDropped(files: File[]): Promise<void> {
  try {
    const uploaded = await upload(files);
    if (uploaded) await importPaths(uploaded.paths);
  } catch (e) {
    importError.set(errorMessage(e));
  }
}

export async function importFilesDialog(): Promise<void> {
  await importPaths(await pickActivityFiles());
}

export async function importFolderDialog(): Promise<void> {
  const folder = await pickFolder("Import a folder (activity files, or a GoldenCheetah athlete folder)");
  if (folder) await importPaths([folder]);
}

export async function importGcAthleteDialog(): Promise<void> {
  const folder = await pickFolder("Select a GoldenCheetah athlete folder (containing config/ and activities/)");
  if (!folder) return;
  try {
    await api.importGcAthlete(folder, "ask");
  } catch (e) {
    importError.set(errorMessage(e));
  }
}

/**
 * Scans the library for sessions recorded twice, after saying what it
 * does: close pairs are stacked, others move to the review list.
 */
export async function scanDuplicatesDialog(): Promise<void> {
  const ask =
    "Look for sessions recorded twice in the library? Recordings matching within your tolerances (Settings → Import matching) are " +
    "stacked: merged, keeping the one you edited (or the device file, or the one imported first) and adding what the " +
    "other has, with both hidden so the merge can be undone from the merged activity. Other matches move to the " +
    "review list, tagged as duplicates, for you to merge, keep or skip.";
  if (!(await askConfirm(ask, { action: "Scan library" }))) return;
  try {
    await api.duplicatesScan();
    notify("Looking for duplicates in the background…");
  } catch (e) {
    importError.set(errorMessage(e));
  }
}

/** Reports that need a decision: likely duplicates. */
export function needsDecision(reports: ImportReport[]): ImportReport[] {
  return reports.filter((r) => r.outcome.status === "likely_duplicate");
}

/**
 * Whether an auto-import found anything worth telling: it reads every file
 * in the watched folders, most of them known or ignored.
 */
export function autoImportNews(reports: ImportReport[]): boolean {
  return reports.some((r) => r.outcome.status !== "duplicate" && r.outcome.status !== "ignored");
}

/** What a folder scan that found nothing new checked, in a sentence. */
export function nothingNewDetail(reports: ImportReport[]): string {
  const files = (status: string) => new Set(reports.filter((r) => r.outcome.status === status).map((r) => r.path)).size;
  const checked = new Set(reports.map((r) => r.path)).size;
  if (checked === 0) return "The watched folders have no files (modified in the chosen timeframe).";
  const parts = [
    [files("duplicate"), "already imported"],
    [files("ignored"), "not offered again"],
  ] as const;
  const which = parts
    .filter(([n]) => n > 0)
    .map(([n, label]) => `${n} ${label}`)
    .join(", ");
  return `Checked ${checked} ${checked === 1 ? "file" : "files"}: ${which}.`;
}

/** One-line summary of an import's outcomes. */
export function summarise(reports: ImportReport[]): string {
  const count = (s: string) => reports.filter((r) => r.outcome.status === s).length;
  const parts = [
    [count("imported") + count("replaced"), "imported"],
    [count("merged"), "merged"],
    [count("matched"), "stacked onto library activities (each can be undone from its Merged from button)"],
    [count("staged"), "waiting for review"],
    [count("duplicate"), "already imported"],
    [count("likely_duplicate"), "possible duplicates"],
    [count("skipped"), "skipped"],
    [count("failed"), "failed"],
  ] as const;
  return parts
    .filter(([n]) => n > 0)
    .map(([n, label]) => `${n} ${label}`)
    .join(", ") || "nothing to import";
}
