// The athlete this window has open travels with every command, in a
// header the app's IPC and harrier-server both read, so windows and
// browsers can have different athletes open at once. Commands are sent
// through `window.__TAURI_INTERNALS__.invoke` (the app's, or server.ts's
// stand-in), so wrapping it here covers the generated bindings, `invoke`
// and the raw stream commands alike.

/** The header the backend reads the athlete from. */
export const ATHLETE_HEADER = "Harrier-Athlete";

let openId: number | null = null;

/** Sends `id` with commands from now on; null sends none (the library's most recent). */
export function setAthleteId(id: number | null): void {
  openId = id;
}

/** The athlete sent with commands, if any. */
export function athleteId(): number | null {
  return openId;
}

const names = new Map<number, string>();

/** The athletes' names, for saying whose job another athlete's is. */
export function setAthleteNames(athletes: { id: number; name: string }[]): void {
  names.clear();
  for (const a of athletes) names.set(a.id, a.name);
}

/** What a window needs of job progress to choose what it shows. */
type Progress = { job_id: number; label: string; finished: boolean; athlete: number | null; waiting: number[] };

/**
 * Whether a window with athlete `open` shows `p`: its athlete's jobs, the
 * library's (backups), and another athlete's while it holds up one of
 * this athlete's jobs (jobs run one at a time); a job shown is shown to
 * the end. `shown` holds the jobs being shown and is kept up to date.
 */
export function showsProgress(p: Progress, shown: Set<number>, open: number | null = openId): boolean {
  const shows = open === null || p.athlete === null || p.athlete === open || p.waiting.includes(open) || shown.has(p.job_id);
  if (shows && !p.finished) shown.add(p.job_id);
  else shown.delete(p.job_id);
  return shows;
}

/** `p`, its label naming the athlete when it is another athlete's job. */
export function labelled<P extends Progress>(p: P, open: number | null = openId): P {
  if (p.athlete === null || p.athlete === open) return p;
  return { ...p, label: `${p.label} for ${names.get(p.athlete) ?? "another athlete"}` };
}

type Invoke = (cmd: string, args?: unknown, options?: { headers?: unknown }) => Promise<unknown>;

/**
 * `headers` as a plain object with the athlete added: Tauri's IPC spreads
 * the headers it is given into its request, which drops a `Headers`.
 */
export function withAthlete(headers: unknown, id: number | null = openId): Record<string, string> {
  const plain: Record<string, string> =
    headers instanceof Headers || Array.isArray(headers)
      ? Object.fromEntries(new Headers(headers as HeadersInit))
      : { ...((headers ?? {}) as Record<string, string>) };
  if (id !== null) plain[ATHLETE_HEADER] = String(id);
  return plain;
}

/** Makes every command but Tauri's own plugins' carry the open athlete. */
export function installAthleteHeader(win: Window = window): void {
  const internals = (win as unknown as { __TAURI_INTERNALS__?: { invoke: Invoke } }).__TAURI_INTERNALS__;
  if (!internals) return;
  const inner = internals.invoke.bind(internals);
  internals.invoke = (cmd, args, options) =>
    cmd.startsWith("plugin:") ? inner(cmd, args, options) : inner(cmd, args, { ...options, headers: withAthlete(options?.headers) });
}
