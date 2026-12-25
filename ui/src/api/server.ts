// When harrier-server serves the UI (it marks the page with
// `<meta name="harrier-server">`), commands go over HTTP instead of
// Tauri's IPC. `installServerTransport` provides the hooks
// `@tauri-apps/api` calls (`window.__TAURI_INTERNALS__`), so the
// generated bindings, `invoke` and event listeners work unchanged:
// commands are `POST /api/invoke/<command>` and events arrive from
// `GET /api/events`. See docs/adr/0001-optional-library-server.md.

type Callback = (data: unknown) => void;

/** What the transport talks through; tests pass their own. */
export interface ServerTransportOptions {
  fetch?: typeof fetch;
  EventSource?: typeof EventSource;
}

/** The serving harrier-server's version, or null when it did not serve the page. */
export function serverVersion(doc: Document = document): string | null {
  return doc.querySelector('meta[name="harrier-server"]')?.getAttribute("content") ?? null;
}

/** True when harrier-server served this page. */
export function servedByServer(doc: Document = document): boolean {
  return serverVersion(doc) !== null;
}

/**
 * True when the Harrier app shows this page, in a frame of its own page
 * (ui/public/server-frame.html), rather than a browser tab.
 */
export function inAppShell(win: Window = window): boolean {
  return win.self !== win.top;
}

/** Asks the Harrier app framing this page to go back to its own library. */
export function disconnectApp(win: Window = window): void {
  win.parent.postMessage({ type: "harrier-disconnect" }, "*");
}

/**
 * Asks the Harrier app framing this page to show the server at `address`
 * instead. The app checks that it answers, then restarts showing it, so
 * this only settles when it does not: it rejects with the app's message.
 */
export function connectApp(address: string, win: Window = window): Promise<never> {
  return new Promise((_, reject) => {
    const answer = (e: MessageEvent) => {
      const data = e.data as { type?: unknown; message?: unknown } | null;
      if (e.source !== win.parent || !APP_ORIGINS.includes(e.origin) || data?.type !== "harrier-connect-failed") return;
      win.removeEventListener("message", answer);
      reject({ message: String(data.message) });
    };
    win.addEventListener("message", answer);
    win.parent.postMessage({ type: "harrier-connect", address }, "*");
  });
}

/**
 * Where the app's own pages come from (Tauri's local origin, or the Vite
 * dev server in development): only they may pass menu items and answers in.
 */
export const APP_ORIGINS = ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost", "http://localhost:5173"];

/** The event the app's menu bar sends its items' action ids as. */
const MENU_ACTION = "menu-action";

/** A failed request as commands' errors are: `{ message }`. */
export async function errorOf(res: Response): Promise<{ message: string }> {
  try {
    const body: unknown = await res.json();
    if (body && typeof body === "object" && typeof (body as { message?: unknown }).message === "string") {
      return { message: (body as { message: string }).message };
    }
  } catch {
    // Not JSON: say what the status was.
  }
  return { message: `The server answered ${res.status} ${res.statusText}`.trim() };
}

/** Routes the page's IPC to the server that served it. */
export function installServerTransport(win: Window = window, options: ServerTransportOptions = {}): void {
  const send = options.fetch ?? win.fetch.bind(win);
  const Source = options.EventSource ?? (win as Window & typeof globalThis).EventSource;
  const callbacks = new Map<number, Callback>();
  const listeners = new Map<string, Set<number>>();
  let nextId = 1;
  let source: EventSource | null = null;
  // Framed by the app: its menu bar and zoom are this page's.
  const framed = inAppShell(win);

  function register(callback: Callback, once = false): number {
    const id = nextId++;
    callbacks.set(id, (data) => {
      if (once) callbacks.delete(id);
      callback(data);
    });
    return id;
  }

  function emit(event: string, payload: unknown): void {
    for (const id of [...(listeners.get(event) ?? [])]) callbacks.get(id)?.({ event, id, payload });
  }

  function connect(): void {
    if (source) return;
    source = new Source("/api/events");
    source.onmessage = (e: MessageEvent) => {
      try {
        const { event, payload } = JSON.parse(String(e.data)) as { event: string; payload: unknown };
        emit(event, payload);
      } catch {
        // Not an event of ours.
      }
    };
  }

  function plugin(cmd: string, args: Record<string, unknown>): unknown {
    switch (cmd) {
      case "plugin:event|listen": {
        const event = String(args.event);
        const id = Number(args.handler);
        if (!listeners.has(event)) listeners.set(event, new Set());
        listeners.get(event)!.add(id);
        connect();
        return id;
      }
      case "plugin:event|unlisten":
        listeners.get(String(args.event))?.delete(Number(args.eventId));
        return null;
      case "plugin:event|emit":
      case "plugin:event|emit_to":
        emit(String(args.event), args.payload);
        return null;
      case "plugin:webview|set_webview_zoom":
        // The app zooms its webview, as for its own library, so vh, vw and
        // window sizes stay the window's. CSS zoom, the only zoom a
        // browser tab offers a page, scales them too.
        if (framed) win.parent.postMessage({ type: "harrier-zoom", value: args.value }, "*");
        else win.document.documentElement.style.setProperty("zoom", String(args.value));
        return null;
      default:
        throw { message: "Not available in the browser: use the Harrier app on the server's computer." };
    }
  }

  // The framing page passes the menu bar's chosen items in, and gets the
  // shortcuts to show on them.
  if (framed) {
    win.addEventListener("message", (e: MessageEvent) => {
      if (e.source !== win.parent || !APP_ORIGINS.includes(e.origin)) return;
      const data = e.data as { type?: unknown; action?: unknown } | null;
      if (data?.type === "harrier-menu-action" && typeof data.action === "string") emit(MENU_ACTION, data.action);
    });
  }

  async function invoke(cmd: string, args: unknown = {}, options: { headers?: Record<string, string> } = {}): Promise<unknown> {
    if (cmd.startsWith("plugin:")) return plugin(cmd, (args ?? {}) as Record<string, unknown>);
    if (cmd === "set_menu_shortcuts" && framed) {
      win.parent.postMessage({ type: "harrier-menu-shortcuts", shortcuts: (args as { shortcuts?: unknown })?.shortcuts ?? [] }, "*");
      return null;
    }
    if (cmd === "set_menu_athletes" && framed) {
      const { athletes, current } = (args ?? {}) as { athletes?: unknown; current?: unknown };
      win.parent.postMessage({ type: "harrier-menu-athletes", athletes: athletes ?? [], current: current ?? null }, "*");
      return null;
    }
    const res = await send(`/api/invoke/${cmd}`, {
      method: "POST",
      // The athlete the page has open travels as a header (athlete.ts).
      headers: { ...options.headers, "Content-Type": "application/json" },
      body: JSON.stringify(args ?? {}),
    });
    if (!res.ok) throw await errorOf(res);
    const type = res.headers.get("Content-Type") ?? "";
    return type.startsWith("application/octet-stream") ? res.arrayBuffer() : res.json();
  }

  const w = win as unknown as Record<string, unknown>;
  w.__TAURI_INTERNALS__ = {
    invoke,
    transformCallback: register,
    unregisterCallback: (id: number) => callbacks.delete(id),
    runCallback: (id: number, data: unknown) => callbacks.get(id)?.(data),
    callbacks,
    convertFileSrc: (path: string) => path,
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { windowLabel: "main", label: "main" },
    },
  };
  w.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener: (_event: string, id: number) => callbacks.delete(id),
  };
}
