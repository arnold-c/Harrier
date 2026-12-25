// The UI's single door to the backend. Views use `api` for commands; charts
// never call it directly but go through `resolve` via the chart host.

import { invoke } from "@tauri-apps/api/core";
import { commands, events } from "./bindings";
import type {
  StreamChannel as Channel,
  ChartScriptChange,
  DataRequest,
  JobProgress,
  RequestEnvelope,
} from "./bindings";
import { decodeResults, decodeStreams } from "./raw";
import type { DecodedResult, Streams } from "./raw";
import { inAppShell, servedByServer } from "./server";
import { labelled, showsProgress } from "./athlete";

export * from "./bindings";
export type { DecodedResult, DecodedSeries, Streams } from "./raw";

export const api = commands;

export { connectApp, disconnectApp, inAppShell, servedByServer, serverVersion } from "./server";

/**
 * True when a backend answers commands: the Tauri shell, or the
 * harrier-server that served the page (server.ts) rather than a plain
 * browser with no backend.
 */
export function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/**
 * True when the app's menu bar runs the menu items and their shortcuts:
 * in the app, with its own library or framing a server's pages
 * (server.ts passes the items' actions in), but not in a browser.
 */
export function hasMenuBar(): boolean {
  return inTauri() && (!servedByServer() || inAppShell());
}

/** A command error's message. */
export function errorMessage(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return String(e);
}

let nextId = 0;

/** Resolves chart data requests in one call, stream arrays as raw floats. */
export async function resolve(requests: DataRequest[]): Promise<DecodedResult[]> {
  if (requests.length === 0) return [];
  const envelopes: RequestEnvelope[] = requests.map((request) => ({ schema: 1, id: `r${nextId++}`, request }));
  const bytes = await invoke<ArrayBuffer>("resolve_requests_raw", { requests: envelopes });
  const byId = new Map(decodeResults(bytes).map((e) => [e.id, e.result]));
  return envelopes.map(
    (e) => byId.get(e.id) ?? { kind: "error" as const, message: "missing result" },
  );
}

/** Full-resolution channels of an activity. */
export async function getStreams(id: number, channels: Channel[]): Promise<Streams> {
  return decodeStreams(await invoke<ArrayBuffer>("get_streams", { id, channels }));
}

const jobListeners = new Set<(p: JobProgress) => void>();
const shownJobs = new Set<number>();
let jobEvents: Promise<unknown> | null = null;

/**
 * Calls `cb` with the progress of the jobs this window shows: its
 * athlete's, the library's, and other athletes' while they hold one of
 * its athlete's up (see `showsProgress`). One listener decides for all,
 * so every caller sees the same jobs.
 */
export function onJobProgress(cb: (p: JobProgress) => void): Promise<() => void> {
  jobListeners.add(cb);
  jobEvents ??= events.jobsProgress.listen((e) => {
    if (!showsProgress(e.payload, shownJobs)) return;
    const p = labelled(e.payload);
    for (const listener of [...jobListeners]) listener(p);
  });
  return jobEvents.then(() => () => void jobListeners.delete(cb));
}

/** A chart script was saved or deleted in the scripts folder. */
export function onChartScriptChanged(cb: (c: ChartScriptChange) => void): Promise<() => void> {
  return events.chartScriptChanged.listen((e) => cb(e.payload));
}

export function onMenu(cb: (action: string) => void): Promise<() => void> {
  return events.menuAction.listen((e) => cb(e.payload));
}
