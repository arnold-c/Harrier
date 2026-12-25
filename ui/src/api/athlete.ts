// The athlete this window has open travels with every command, in a
// header the app's IPC and harrier-server both read, so windows and
// browsers can have different athletes open at once. tauri-core.ts adds
// it to every `invoke`: the generated bindings', and the raw stream
// commands'.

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

/**
 * `headers` as a plain object with the athlete added: Tauri's postMessage
 * IPC sends the headers as JSON, which drops a `Headers`, and server.ts
 * spreads them into its request.
 */
export function withAthlete(headers: unknown, id: number | null = openId): Record<string, string> {
  const plain: Record<string, string> =
    headers instanceof Headers || Array.isArray(headers)
      ? Object.fromEntries(new Headers(headers as HeadersInit))
      : { ...((headers ?? {}) as Record<string, string>) };
  if (id !== null) plain[ATHLETE_HEADER] = String(id);
  return plain;
}
