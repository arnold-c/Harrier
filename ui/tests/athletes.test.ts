import { afterEach, describe, expect, it, vi } from "vitest";
import { ATHLETE_HEADER, installAthleteHeader, setAthleteId, withAthlete } from "../src/api/athlete";
import { athleteOfMenuItem, keptAthlete } from "../src/state/athletes";

afterEach(() => {
  setAthleteId(null);
  delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
});

describe("the open athlete's header", () => {
  it("adds the athlete to headers as a plain object, whatever form they came in", () => {
    expect(withAthlete(undefined, 3)).toEqual({ [ATHLETE_HEADER]: "3" });
    expect(withAthlete({ "X-A": "a" }, 3)).toEqual({ "X-A": "a", [ATHLETE_HEADER]: "3" });
    expect(withAthlete(new Headers({ "X-A": "a" }), 3)).toEqual({ "x-a": "a", [ATHLETE_HEADER]: "3" });
    expect(withAthlete([["X-A", "a"]], null)).toEqual({ "x-a": "a" });
  });

  it("goes with every command but Tauri's plugins'", async () => {
    const inner = vi.fn(async (_cmd: string, _args?: unknown, _options?: unknown) => null);
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = { invoke: inner };
    installAthleteHeader(window);
    setAthleteId(7);
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: typeof inner } }).__TAURI_INTERNALS__;
    await internals.invoke("seasons_list", {}, undefined);
    await internals.invoke("plugin:event|listen", { event: "x" }, undefined);
    expect(inner.mock.calls[0]).toEqual(["seasons_list", {}, { headers: { [ATHLETE_HEADER]: "7" } }]);
    expect(inner.mock.calls[1]).toEqual(["plugin:event|listen", { event: "x" }, undefined]);
  });
});

describe("athletes", () => {
  it("reads the athlete a menu item switches to", () => {
    expect(athleteOfMenuItem("athlete-open:12")).toBe(12);
    expect(athleteOfMenuItem("athlete-open:x")).toBeNull();
    expect(athleteOfMenuItem("athlete-settings")).toBeNull();
  });

  it("keeps the window's athlete only when it is an id", () => {
    const storage = (v: string | null) => ({ getItem: () => v });
    expect(keptAthlete(storage("4"))).toBe(4);
    expect(keptAthlete(storage(null))).toBeNull();
    expect(keptAthlete(storage("me"))).toBeNull();
    expect(keptAthlete(storage("0"))).toBeNull();
  });
});
