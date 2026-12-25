import { afterEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ATHLETE_HEADER, labelled, setAthleteId, setAthleteNames, showsProgress, withAthlete } from "../src/api/athlete";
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

  it("goes with every command, through Tauri's own read-only invoke", async () => {
    const inner = vi.fn(async (_cmd: string, _args?: unknown, _options?: unknown) => null);
    // As Tauri defines it: read-only, so it cannot be wrapped.
    const internals = {};
    Object.defineProperty(internals, "invoke", { value: inner });
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = internals;
    setAthleteId(7);
    await invoke("seasons_list", {}, { headers: { "X-A": "a" } });
    expect(inner.mock.calls[0]).toEqual(["seasons_list", {}, { headers: { "X-A": "a", [ATHLETE_HEADER]: "7" } }]);
    setAthleteId(null);
    await invoke("seasons_list");
    expect(inner.mock.calls[1][2]).toEqual({ headers: {} });
  });
});

describe("job progress", () => {
  const job = (job_id: number, athlete: number | null, waiting: number[] = [], finished = false) => ({
    job_id,
    label: "Import",
    finished,
    athlete,
    waiting,
  });

  it("shows the athlete's jobs and the library's, not other athletes'", () => {
    const shown = new Set<number>();
    expect(showsProgress(job(1, 1), shown, 1)).toBe(true);
    expect(showsProgress(job(2, null), shown, 1)).toBe(true);
    expect(showsProgress(job(3, 2), shown, 1)).toBe(false);
  });

  it("shows another athlete's job while it holds this athlete's up, to its end", () => {
    const shown = new Set<number>();
    expect(showsProgress(job(3, 2, [1]), shown, 1)).toBe(true);
    // This athlete's job has started; the other's still finishes in view.
    expect(showsProgress(job(3, 2, [], true), shown, 1)).toBe(true);
    expect(shown.size).toBe(0);
    expect(showsProgress(job(3, 2, [], true), shown, 1)).toBe(false);
  });

  it("names the athlete of another athlete's job", () => {
    setAthleteNames([{ id: 2, name: "Sam" }]);
    expect(labelled(job(3, 2), 1).label).toBe("Import for Sam");
    expect(labelled(job(4, 1), 1).label).toBe("Import");
    expect(labelled(job(5, 9), 1).label).toBe("Import for another athlete");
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
