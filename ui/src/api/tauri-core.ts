// Stands in for "@tauri-apps/api/core" in every module of the UI (see the
// `athleteInvoke` plugin in vite.config.ts), so every command carries the
// window's athlete (athlete.ts), whether it goes through the app's IPC or
// a server's pages' transport (server.ts). Tauri's own
// `__TAURI_INTERNALS__.invoke` is read-only, so it cannot be wrapped there.
// Tauri's packages import their core relatively, so they keep the real one.

import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import type { InvokeArgs, InvokeOptions } from "@tauri-apps/api/core";
import { withAthlete } from "./athlete";

export * from "@tauri-apps/api/core";

/** Tauri's `invoke`, sending the window's athlete with the command. */
export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  return tauriInvoke<T>(cmd, args, { ...options, headers: withAthlete(options?.headers) });
}
