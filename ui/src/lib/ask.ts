// In-app text and confirmation dialogs. The macOS web view answers
// `window.prompt` with null and does not show `window.confirm` reliably, so
// actions that ask first ("Create segment", renames, deletes) went nowhere.
// Also the path browser, for choosing a path on a server's computer.
// `Dialogs.svelte` shows the queue below.

import { writable } from "svelte/store";

/** A folder or file to choose by looking through the server's folders. */
export interface PathRequest {
  /** An existing folder or file, or a file to create. */
  kind: "folder" | "file" | "new file";
  title: string;
  /** The files shown, by extension; all when empty. */
  extensions?: string[];
  /** The path set now, to start from. */
  current?: string | null;
  /** A new file's name when none is set yet. */
  name?: string;
  /** Only the folders the server allows backups in (its backup roots). */
  backup?: boolean;
}

export type Ask =
  | { kind: "text"; title: string; value: string; resolve: (value: string | null) => void }
  | { kind: "confirm"; title: string; action: string; danger: boolean; resolve: (ok: boolean) => void }
  | { kind: "tell"; title: string; detail: string; resolve: () => void }
  | { kind: "path"; title: string; request: PathRequest; resolve: (path: string | null) => void };

/** Open dialogs, oldest first; only the first is shown. */
export const asks = writable<Ask[]>([]);

/** Short messages shown as toasts by `Jobs.svelte`. */
export const notices = writable<string[]>([]);

function enqueue<T>(make: (resolve: (v: T) => void) => Ask): Promise<T> {
  return new Promise<T>((resolve) => {
    const ask = make((v) => {
      asks.update((q) => q.filter((a) => a !== ask));
      resolve(v);
    });
    asks.update((q) => [...q, ask]);
  });
}

/** Asks for a line of text; null when cancelled. */
export function askText(title: string, value = ""): Promise<string | null> {
  return enqueue((resolve) => ({ kind: "text", title, value, resolve }));
}

/** Asks to go ahead with an action; false when cancelled. */
export function askConfirm(title: string, opts: { action?: string; danger?: boolean } = {}): Promise<boolean> {
  return enqueue((resolve) => ({ kind: "confirm", title, action: opts.action ?? "OK", danger: opts.danger ?? false, resolve }));
}

/** Asks for a path on the server's computer, by looking through its folders; null when cancelled. */
export function askPath(request: PathRequest): Promise<string | null> {
  return enqueue((resolve) => ({ kind: "path", title: request.title, request, resolve }));
}

/** Tells the user something worth stopping for, with an OK button. */
export function tell(title: string, detail = ""): Promise<void> {
  return enqueue<void>((resolve) => ({ kind: "tell", title, detail, resolve }));
}

export function notify(text: string): void {
  notices.update((n) => [...n, text]);
}
