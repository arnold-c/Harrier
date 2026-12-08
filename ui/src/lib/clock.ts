// A replay clock: seconds since a common start, advancing at a chosen rate
// while playing and stopping at the end. Replays on the map and the segment
// tiles read it, so everything showing one replay stays in step.

import { writable } from "svelte/store";
import type { Readable } from "svelte/store";

export type ClockState = { t: number; total: number; playing: boolean; rate: number };

export interface ReplayClock extends Readable<ClockState> {
  play(): void;
  pause(): void;
  toggle(): void;
  seek(t: number): void;
  setRate(rate: number): void;
  /** The replay's length; the clock stops there. Resets to the start when it changes. */
  setTotal(total: number): void;
}

export const RATES = [1, 2, 5, 10, 30, 60];

type Frames = { now(): number; request(cb: (now: number) => void): number; cancel(id: number): void };

const browserFrames: Frames = {
  now: () => performance.now(),
  request: (cb) => requestAnimationFrame(cb),
  cancel: (id) => cancelAnimationFrame(id),
};

export function createClock(frames: Frames = browserFrames): ReplayClock {
  const store = writable<ClockState>({ t: 0, total: 0, playing: false, rate: 10 });
  let state: ClockState = { t: 0, total: 0, playing: false, rate: 10 };
  let frame = 0;
  let last = 0;

  const set = (patch: Partial<ClockState>) => {
    state = { ...state, ...patch };
    store.set(state);
  };

  function tick(now: number) {
    if (!state.playing) return;
    const t = Math.min(state.total, state.t + ((now - last) / 1000) * state.rate);
    last = now;
    if (t >= state.total) set({ t, playing: false });
    else {
      set({ t });
      frame = frames.request(tick);
    }
  }

  function pause() {
    frames.cancel(frame);
    if (state.playing) set({ playing: false });
  }

  function play() {
    if (state.total <= 0) return;
    frames.cancel(frame);
    last = frames.now();
    set({ playing: true, t: state.t >= state.total ? 0 : state.t });
    frame = frames.request(tick);
  }

  return {
    subscribe: store.subscribe,
    play,
    pause,
    toggle: () => (state.playing ? pause() : play()),
    seek(t) {
      pause();
      set({ t: Math.max(0, Math.min(state.total, t)) });
    },
    setRate: (rate) => set({ rate }),
    setTotal(total) {
      if (total === state.total) return;
      pause();
      set({ total, t: 0 });
    },
  };
}
