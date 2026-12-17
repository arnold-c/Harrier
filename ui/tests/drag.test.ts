import { afterEach, describe, expect, it, vi } from "vitest";
import { get } from "svelte/store";
import { draggable, dragging, dropzone, setHitTest } from "../src/lib/drag";

function ptr(type: string, x: number, y: number, extra: Record<string, unknown> = {}): Event {
  const e = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(e, { clientX: x, clientY: y, pointerId: 1, button: 0, altKey: false, ...extra });
  return e;
}

describe("pointer drag and drop", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });

  function setup() {
    const source = document.createElement("button");
    const zone = document.createElement("div");
    const inner = document.createElement("span");
    zone.appendChild(inner);
    document.body.append(source, zone);
    const ondrop = vi.fn();
    const drag = draggable(source, { kind: "workout", id: "builtin:run-easy-45", label: "Easy run" });
    const drop = dropzone(zone, { ondrop });
    setHitTest((x) => (x > 100 ? inner : source));
    return { source, zone, ondrop, cleanup: () => (drag.destroy(), drop.destroy()) };
  }

  it("drops on the zone under the pointer after the threshold", () => {
    const { source, zone, ondrop, cleanup } = setup();
    source.dispatchEvent(ptr("pointerdown", 10, 10));
    window.dispatchEvent(ptr("pointermove", 12, 11));
    expect(get(dragging)).toBeNull();
    window.dispatchEvent(ptr("pointermove", 150, 10));
    expect(get(dragging)?.over).toBe(zone);
    expect(zone.classList.contains("drop-over")).toBe(true);
    expect(document.querySelector(".drag-ghost")?.textContent).toBe("Easy run");
    window.dispatchEvent(ptr("pointerup", 150, 10, { altKey: true }));
    expect(ondrop).toHaveBeenCalledWith({ kind: "workout", id: "builtin:run-easy-45", label: "Easy run" }, true);
    expect(get(dragging)).toBeNull();
    expect(document.querySelector(".drag-ghost")).toBeNull();
    cleanup();
  });

  it("a click without movement is not a drop", () => {
    const { source, ondrop, cleanup } = setup();
    source.dispatchEvent(ptr("pointerdown", 150, 10));
    window.dispatchEvent(ptr("pointerup", 150, 10));
    expect(ondrop).not.toHaveBeenCalled();
    cleanup();
  });

  it("zones can refuse a kind", () => {
    const { source, zone, ondrop, cleanup } = setup();
    dropzone(zone, { accepts: ["planned"], ondrop });
    source.dispatchEvent(ptr("pointerdown", 10, 10));
    window.dispatchEvent(ptr("pointermove", 150, 10));
    window.dispatchEvent(ptr("pointerup", 150, 10));
    expect(ondrop).not.toHaveBeenCalled();
    cleanup();
  });
});
