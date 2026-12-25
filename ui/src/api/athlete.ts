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
