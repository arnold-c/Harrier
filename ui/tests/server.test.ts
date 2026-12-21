import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { installServerTransport, servedByServer, serverVersion } from "../src/api/server";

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
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  document.head.innerHTML = "";
  FakeSource.last = null;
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

  it("refuses the app's native features", async () => {
    install(async () => reply(null));
    await expect(invoke("plugin:dialog|open", {})).rejects.toHaveProperty("message");
  });
});
