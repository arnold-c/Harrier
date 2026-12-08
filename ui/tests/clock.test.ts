import { get } from "svelte/store";
import { describe, expect, it } from "vitest";
import { createClock } from "../src/lib/clock";

/** Frames driven by hand: `step(ms)` runs the pending frame `ms` later. */
function manualFrames() {
  let now = 0;
  let pending: ((now: number) => void) | null = null;
  return {
    now: () => now,
    request(cb: (now: number) => void) {
      pending = cb;
      return 1;
    },
    cancel() {
      pending = null;
    },
    step(ms: number) {
      now += ms;
      const cb = pending;
      pending = null;
      cb?.(now);
    },
  };
}

describe("replay clock", () => {
  it("advances at its rate and stops at the end", () => {
    const frames = manualFrames();
    const clock = createClock(frames);
    clock.setTotal(30);
    clock.setRate(10);
    clock.play();
    frames.step(1000);
    expect(get(clock).t).toBe(10);
    clock.pause();
    frames.step(1000);
    expect(get(clock).t).toBe(10);
    clock.play();
    frames.step(5000);
    expect(get(clock)).toMatchObject({ t: 30, playing: false });
  });

  it("restarts after the end, seeks within it and resets on a new length", () => {
    const frames = manualFrames();
    const clock = createClock(frames);
    clock.setTotal(5);
    clock.seek(99);
    expect(get(clock).t).toBe(5);
    clock.play();
    expect(get(clock)).toMatchObject({ t: 0, playing: true });
    clock.setTotal(8);
    expect(get(clock)).toMatchObject({ t: 0, total: 8, playing: false });
  });
});
