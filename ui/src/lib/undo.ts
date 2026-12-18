// Undo and redo over a sequence of values: what was, what is, and what was
// undone. Recording a new value drops what was undone.

export type History<T> = {
  past: T[];
  present: T;
  future: T[];
};

/** How many earlier values a history keeps. */
const LIMIT = 100;

export function startHistory<T>(present: T): History<T> {
  return { past: [], present, future: [] };
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** `h` moved on to `next`; unchanged when `next` equals the present value. */
export function record<T>(h: History<T>, next: T): History<T> {
  if (same(h.present, next)) return h;
  return { past: [...h.past, h.present].slice(-LIMIT), present: next, future: [] };
}

export const canUndo = (h: History<unknown>): boolean => h.past.length > 0;
export const canRedo = (h: History<unknown>): boolean => h.future.length > 0;

/** `h` back one value; unchanged when there is none. */
export function undo<T>(h: History<T>): History<T> {
  if (!canUndo(h)) return h;
  return { past: h.past.slice(0, -1), present: h.past[h.past.length - 1], future: [h.present, ...h.future] };
}

/** `h` forward one undone value; unchanged when there is none. */
export function redo<T>(h: History<T>): History<T> {
  if (!canRedo(h)) return h;
  return { past: [...h.past, h.present], present: h.future[0], future: h.future.slice(1) };
}
