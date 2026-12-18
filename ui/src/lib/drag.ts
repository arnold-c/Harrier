// Drag and drop with pointer events rather than HTML5 drag and drop, so
// the desktop shell's file-drop handling cannot swallow it. `draggable`
// makes an element pick up a payload once the pointer moves a few pixels;
// `dropzone` marks where it can land. Holding Alt (Option) on release
// asks for a copy instead of a move.

import { writable } from "svelte/store";

/** What is being dragged: library or planned workouts, or a plan phase's slots (by index). */
export type DragPayload =
  | { kind: "workout"; id: string; label: string }
  | { kind: "planned"; id: number; label: string }
  | { kind: "slots"; phase: number; slots: number[]; label: string };

export type DropOptions = {
  accepts?: DragPayload["kind"][];
  ondrop: (payload: DragPayload, copy: boolean) => void;
};

/** The drag in progress, and the zone under the pointer, for highlighting. */
export const dragging = writable<{ payload: DragPayload; over: HTMLElement | null } | null>(null);

const zones = new Map<HTMLElement, DropOptions>();

/** Pixels the pointer moves before a press becomes a drag. */
const THRESHOLD = 5;

/** The element under a point; replaceable in tests. */
let hitTest = (x: number, y: number): Element | null =>
  typeof document.elementFromPoint === "function" ? document.elementFromPoint(x, y) : null;

export function setHitTest(f: typeof hitTest): void {
  hitTest = f;
}

/** The drop zone at a point that accepts `payload`, if any. */
export function zoneAt(x: number, y: number, payload: DragPayload): HTMLElement | null {
  let el = hitTest(x, y);
  while (el) {
    const opts = zones.get(el as HTMLElement);
    if (opts && (!opts.accepts || opts.accepts.includes(payload.kind))) return el as HTMLElement;
    el = el.parentElement;
  }
  return null;
}

export function dropzone(node: HTMLElement, opts: DropOptions) {
  zones.set(node, opts);
  node.dataset.dropzone = "";
  return {
    update(next: DropOptions) {
      zones.set(node, next);
    },
    destroy() {
      zones.delete(node);
    },
  };
}

export function draggable(node: HTMLElement, payload: DragPayload) {
  let current = payload;
  let start: { x: number; y: number; id: number } | null = null;
  let ghost: HTMLElement | null = null;
  let over: HTMLElement | null = null;

  function setOver(el: HTMLElement | null) {
    if (el === over) return;
    over?.classList.remove("drop-over");
    el?.classList.add("drop-over");
    over = el;
    dragging.set({ payload: current, over: el });
  }

  function begin(e: PointerEvent) {
    ghost = document.createElement("div");
    ghost.className = "drag-ghost";
    ghost.textContent = current.label;
    document.body.appendChild(ghost);
    node.classList.add("dragging");
    dragging.set({ payload: current, over: null });
    move(e);
  }

  function move(e: PointerEvent) {
    if (ghost) {
      ghost.style.left = `${e.clientX + 12}px`;
      ghost.style.top = `${e.clientY + 8}px`;
      ghost.classList.toggle("copy", e.altKey);
    }
    setOver(zoneAt(e.clientX, e.clientY, current));
  }

  function end() {
    ghost?.remove();
    ghost = null;
    setOver(null);
    node.classList.remove("dragging");
    dragging.set(null);
    start = null;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("keydown", onKey);
  }

  function onMove(e: PointerEvent) {
    if (!start || e.pointerId !== start.id) return;
    if (!ghost) {
      if (Math.hypot(e.clientX - start.x, e.clientY - start.y) < THRESHOLD) return;
      begin(e);
    }
    move(e);
  }

  function onUp(e: PointerEvent) {
    if (!start || e.pointerId !== start.id) return;
    const wasDragging = ghost !== null;
    const target = wasDragging ? zoneAt(e.clientX, e.clientY, current) : null;
    end();
    if (!wasDragging) return;
    // The click that follows a drag must not open what was dragged.
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, { capture: true }), 0);
    if (target) zones.get(target)?.ondrop(current, e.altKey);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") end();
  }

  function onDown(e: PointerEvent) {
    if (e.button !== 0) return;
    start = { x: e.clientX, y: e.clientY, id: e.pointerId };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("keydown", onKey);
  }

  node.addEventListener("pointerdown", onDown);
  node.style.touchAction = "none";
  return {
    update(next: DragPayload) {
      current = next;
    },
    destroy() {
      end();
      node.removeEventListener("pointerdown", onDown);
    },
  };
}

function swallow(e: Event) {
  e.stopPropagation();
  e.preventDefault();
}
