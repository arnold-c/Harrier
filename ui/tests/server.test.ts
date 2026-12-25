import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { connectApp, inAppShell, installServerTransport, servedByServer, serverVersion } from "../src/api/server";
import { installAthleteHeader, setAthleteId } from "../src/api/athlete";

/** An EventSource the test drives. */
class FakeSource {
  static last: FakeSource | null = null;
  onmessage: ((e: MessageEvent) => void) | null = null;
  constructor(public url: string) {
    FakeSource.last = this;
  }
  send(data: unknown): void {
    this.onmessage?.({ data: JSON.stringify(data) } as MessageEvent);
  }
}

function reply(body: unknown, init: { status?: number; type?: string } = {}): Response {
  const type = init.type ?? "application/json";
  const data = body instanceof ArrayBuffer ? body : JSON.stringify(body);
  return new Response(data, { status: init.status ?? 200, headers: { "Content-Type": type } });
}

function install(fetch: (url: string, init?: RequestInit) => Promise<Response>): void {
  installServerTransport(window, {
    fetch: fetch as typeof globalThis.fetch,
    EventSource: FakeSource as unknown as typeof EventSource,
  });
}

afterEach(() => {
  setAthleteId(null);
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  document.head.innerHTML = "";
  document.body.innerHTML = "";
  FakeSource.last = null;
});

type Internals = {
  invoke(cmd: string, args?: unknown): Promise<unknown>;
  transformCallback(cb: (e: { payload: unknown }) => void): number;
};

/** A page framed by this window, as the app's server-frame.html frames a server's pages. */
function framedPage(fetch: (url: string, init?: RequestInit) => Promise<Response>): { frame: Window; internals: Internals } {
  const iframe = document.createElement("iframe");
  document.body.appendChild(iframe);
  const frame = iframe.contentWindow!;
  installServerTransport(frame, {
    fetch: fetch as typeof globalThis.fetch,
    EventSource: FakeSource as unknown as typeof EventSource,
  });
  return { frame, internals: (frame as unknown as { __TAURI_INTERNALS__: Internals }).__TAURI_INTERNALS__ };
}

/**
 * A message to `frame` from the page framing it, at `origin`. Vitest's
 * global `window` is not jsdom's window, which `frame.parent` is.
 */
function post(frame: Window, data: unknown, origin: string, source: Window = frame.parent): void {
  frame.dispatchEvent(new MessageEvent("message", { data, origin, source }));
}

describe("in the app's frame", () => {
  it("knows it is framed", () => {
    expect(inAppShell()).toBe(false);
    const { frame } = framedPage(async () => reply(null));
    expect(inAppShell(frame)).toBe(true);
  });

  it("runs the menu bar's items the app passes in", async () => {
    const { frame, internals } = framedPage(async () => reply(null));
    const got: unknown[] = [];
    await internals.invoke("plugin:event|listen", {
      event: "menu-action",
      handler: internals.transformCallback((e) => got.push(e.payload)),
    });
    post(frame, { type: "harrier-menu-action", action: "settings" }, "tauri://localhost");
    post(frame, { type: "harrier-menu-action", action: "import-files" }, "https://evil.example.com");
    post(frame, { type: "harrier-menu-action", action: "import-files" }, "tauri://localhost", frame);
    expect(got).toEqual(["settings"]);
  });

  it("gives the menu shortcuts to the app, not the server", async () => {
    const fetch = vi.fn(async () => reply(null));
    const { internals } = framedPage(fetch);
    const sent: unknown[] = [];
    window.addEventListener("message", (e) => sent.push(e.data), { once: true });
    const shortcuts = [{ id: "settings", accelerator: "Cmd+," }];
    expect(await internals.invoke("set_menu_shortcuts", { shortcuts })).toBeNull();
    await new Promise((r) => setTimeout(r, 0));
    expect(sent).toEqual([{ type: "harrier-menu-shortcuts", shortcuts }]);
    expect(fetch).not.toHaveBeenCalled();
  });

  it("gives the athletes to switch between to the app's menu, not the server", async () => {
    const fetch = vi.fn(async () => reply(null));
    const { internals } = framedPage(fetch);
    const sent: unknown[] = [];
    window.addEventListener("message", (e) => sent.push(e.data), { once: true });
    const athletes = [{ id: 1, name: "Me" }, { id: 2, name: "Sam" }];
    expect(await internals.invoke("set_menu_athletes", { athletes, current: 2 })).toBeNull();
    await new Promise((r) => setTimeout(r, 0));
    expect(sent).toEqual([{ type: "harrier-menu-athletes", athletes, current: 2 }]);
    expect(fetch).not.toHaveBeenCalled();
  });

  it("asks the app to switch server, and hears from the app only why it can't", async () => {
    const { frame } = framedPage(async () => reply(null));
    const sent: unknown[] = [];
    window.addEventListener("message", (e) => sent.push(e.data), { once: true });
    const connecting = connectApp("mini.example.com", frame);
    await new Promise((r) => setTimeout(r, 0));
    expect(sent).toEqual([{ type: "harrier-connect", address: "mini.example.com" }]);
    post(frame, { type: "harrier-connect-failed", message: "forged" }, "https://evil.example.com");
    post(frame, { type: "harrier-connect-failed", message: "no server answers" }, "tauri://localhost");
    await expect(connecting).rejects.toEqual({ message: "no server answers" });
  });

  it("has the app zoom its webview, not CSS zoom", async () => {
    const { frame, internals } = framedPage(async () => reply(null));
    const sent: unknown[] = [];
    window.addEventListener("message", (e) => sent.push(e.data), { once: true });
    expect(await internals.invoke("plugin:webview|set_webview_zoom", { label: "main", value: 1.1 })).toBeNull();
    await new Promise((r) => setTimeout(r, 0));
    expect(sent).toEqual([{ type: "harrier-zoom", value: 1.1 }]);
    expect(frame.document.documentElement.style.getPropertyValue("zoom")).toBe("");
  });
});

describe("server transport", () => {
  it("knows a page the server marked", () => {
    expect(servedByServer()).toBe(false);
    document.head.innerHTML = '<meta name="harrier-server" content="0.1.0">';
    expect(servedByServer()).toBe(true);
    expect(serverVersion()).toBe("0.1.0");
  });

  it("posts commands with their arguments", async () => {
    const fetch = vi.fn(async (_url: string, _init?: RequestInit) => reply(["a"]));
    install(fetch);
    expect(await invoke("search", { text: "ride" })).toEqual(["a"]);
    expect(fetch).toHaveBeenCalledWith("/api/invoke/search", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: '{"text":"ride"}',
    });
  });

  it("sends the athlete the page has open with every command", async () => {
    const fetch = vi.fn(async (_url: string, _init?: RequestInit) => reply([]));
    install(fetch);
    installAthleteHeader(window);
    setAthleteId(4);
    await invoke("seasons_list");
    expect(fetch.mock.calls[0][1]?.headers).toEqual({ "Harrier-Athlete": "4", "Content-Type": "application/json" });
    setAthleteId(null);
    await invoke("seasons_list");
    expect(fetch.mock.calls[1][1]?.headers).toEqual({ "Content-Type": "application/json" });
  });

  it("sends an empty object for a command without arguments", async () => {
    const fetch = vi.fn(async (_url: string, _init?: RequestInit) => reply(null));
    install(fetch);
    await invoke("workout_codes", undefined);
    expect(fetch.mock.calls[0][1]?.body).toBe("{}");
  });

  it("gives raw answers as bytes", async () => {
    const bytes = new Uint8Array([1, 2, 3, 4]).buffer;
    install(async () => reply(bytes, { type: "application/octet-stream" }));
    const got = (await invoke("get_streams", { id: 1, channels: [] })) as ArrayBuffer;
    expect(new Uint8Array(got)).toEqual(new Uint8Array([1, 2, 3, 4]));
  });

  it("rejects with the command's message", async () => {
    install(async () => reply({ message: "no such activity" }, { status: 400 }));
    await expect(invoke("get_activity", { id: 9 })).rejects.toEqual({ message: "no such activity" });
  });

  it("says what status a failure without a message had", async () => {
    install(async () => new Response("oops", { status: 502, statusText: "Bad Gateway" }));
    await expect(invoke("seasons_list")).rejects.toEqual({ message: "The server answered 502 Bad Gateway" });
  });

  it("delivers the server's events to listeners until they stop", async () => {
    install(async () => reply(null));
    const got: unknown[] = [];
    const stop = await listen<{ job_id: number }>("jobs-progress", (e) => got.push(e.payload));
    expect(FakeSource.last?.url).toBe("/api/events");
    FakeSource.last!.send({ event: "jobs-progress", payload: { job_id: 3 } });
    FakeSource.last!.send({ event: "chart-script-changed", payload: { path: "a.js" } });
    expect(got).toEqual([{ job_id: 3 }]);
    await stop();
    FakeSource.last!.send({ event: "jobs-progress", payload: { job_id: 4 } });
    expect(got).toEqual([{ job_id: 3 }]);
  });

  it("zooms a browser tab with CSS zoom", async () => {
    install(async () => reply(null));
    await invoke("plugin:webview|set_webview_zoom", { label: "main", value: 1.25 });
    expect(document.documentElement.style.getPropertyValue("zoom")).toBe("1.25");
    document.documentElement.style.removeProperty("zoom");
  });

  it("refuses the app's native features", async () => {
    install(async () => reply(null));
    await expect(invoke("plugin:dialog|open", {})).rejects.toHaveProperty("message");
  });
});
