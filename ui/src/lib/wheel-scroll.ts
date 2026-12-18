// Scrolls a calendar through time with horizontal wheel movement: a
// trackpad swipe sideways, or shift and a mouse wheel. Vertical scrolling
// is left to the page.

import { wheelSteps } from "./calendar";

/** Svelte action: calls `onstep(n)` with whole steps, later (right) positive. */
export function wheelScroll(node: HTMLElement, onstep: (steps: number) => void) {
  let step = onstep;
  let carried = 0;
  let idle: ReturnType<typeof setTimeout> | undefined;

  function onwheel(e: WheelEvent) {
    const delta = Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.shiftKey ? e.deltaY : 0;
    if (delta === 0) return;
    e.preventDefault();
    const r = wheelSteps(carried, delta);
    carried = r.carried;
    if (r.steps !== 0) step(r.steps);
    // A new gesture starts afresh.
    clearTimeout(idle);
    idle = setTimeout(() => (carried = 0), 250);
  }

  node.addEventListener("wheel", onwheel, { passive: false });
  return {
    update(next: (steps: number) => void) {
      step = next;
    },
    destroy() {
      clearTimeout(idle);
      node.removeEventListener("wheel", onwheel);
    },
  };
}
