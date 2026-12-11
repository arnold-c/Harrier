import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { escapeClose } from "../src/lib/escape";

const cleanups: (() => void)[] = [];

function mountPopup(close: () => void, opts?: { zIndex?: number; parent?: HTMLElement }) {
  const node = document.createElement("div");
  if (opts?.zIndex !== undefined) node.style.zIndex = String(opts.zIndex);
  (opts?.parent ?? document.body).append(node);
  const action = escapeClose(node, close);
  const unmount = () => {
    action.destroy();
    node.remove();
  };
  cleanups.push(unmount);
  return { node, action, unmount };
}

function pressEscape(init: KeyboardEventInit = {}) {
  const event = new KeyboardEvent("keydown", { key: "Escape", cancelable: true, bubbles: true, ...init });
  window.dispatchEvent(event);
  return event;
}

afterEach(() => {
  while (cleanups.length) cleanups.pop()!();
  document.body.innerHTML = "";
});

describe("escapeClose", () => {
  it("closes a popup on Escape even when focus is outside it", () => {
    const close = vi.fn();
    mountPopup(close);

    const event = pressEscape();
    expect(close).toHaveBeenCalledTimes(1);
    expect(event.defaultPrevented).toBe(true);
  });

  it("closes only the most recently opened popup when stacked at the same z-index", () => {
    const order: string[] = [];
    const first = mountPopup(() => {
      order.push("first");
      first.unmount();
    }, { zIndex: 100 });
    const second = mountPopup(() => {
      order.push("second");
      second.unmount();
    }, { zIndex: 100 });

    pressEscape();
    expect(order).toEqual(["second"]);

    pressEscape();
    expect(order).toEqual(["second", "first"]);
  });

  it("prefers a higher z-index popup over a lower one regardless of open order", () => {
    const order: string[] = [];
    const confirm = mountPopup(() => {
      order.push("confirm");
      confirm.unmount();
    }, { zIndex: 110 });
    const modal = mountPopup(() => {
      order.push("modal");
      modal.unmount();
    }, { zIndex: 100 });
    const settings = mountPopup(() => {
      order.push("settings");
      settings.unmount();
    }, { zIndex: 91 });

    pressEscape();
    pressEscape();
    pressEscape();
    expect(order).toEqual(["confirm", "modal", "settings"]);
  });

  it("skips popups inside hidden or inert ancestors", () => {
    const shell = document.createElement("div");
    shell.setAttribute("inert", "");
    document.body.append(shell);

    const hiddenWrap = document.createElement("div");
    hiddenWrap.hidden = true;
    document.body.append(hiddenWrap);

    const inShell = vi.fn();
    const inHidden = vi.fn();
    const settings = vi.fn();

    mountPopup(inShell, { zIndex: 100, parent: shell });
    mountPopup(inHidden, { zIndex: 100, parent: hiddenWrap });
    mountPopup(settings, { zIndex: 91 });

    pressEscape();
    expect(settings).toHaveBeenCalledTimes(1);
    expect(inShell).not.toHaveBeenCalled();
    expect(inHidden).not.toHaveBeenCalled();

    shell.removeAttribute("inert");
    pressEscape();
    expect(inShell).toHaveBeenCalledTimes(1);
  });

  it("ignores Escape already handled by an inner control, modified Escape, composing, and other keys", () => {
    const close = vi.fn();
    mountPopup(close);

    const handled = new KeyboardEvent("keydown", { key: "Escape", cancelable: true });
    handled.preventDefault();
    window.dispatchEvent(handled);

    pressEscape({ metaKey: true });
    pressEscape({ ctrlKey: true });
    pressEscape({ altKey: true });
    pressEscape({ shiftKey: true });
    pressEscape({ isComposing: true });
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", cancelable: true }));

    expect(close).not.toHaveBeenCalled();
  });

  it("uses updated callback and stops listening after destroy", () => {
    const first = vi.fn();
    const second = vi.fn();
    const popup = mountPopup(first);

    popup.action.update(second);
    pressEscape();
    expect(first).not.toHaveBeenCalled();
    expect(second).toHaveBeenCalledTimes(1);

    popup.unmount();
    pressEscape();
    expect(second).toHaveBeenCalledTimes(1);
  });
});

function svelteFiles(dir: string): string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...svelteFiles(full));
    else if (entry.name.endsWith(".svelte")) out.push(full);
  }
  return out;
}

describe("popup coverage", () => {
  it("wires use:escapeClose on every modal-backdrop across the UI", () => {
    const files = svelteFiles(join(import.meta.dirname, "../src"));
    const missing: string[] = [];
    for (const file of files) {
      const text = readFileSync(file, "utf8");
      const matches = text.matchAll(/<[^>]*class="[^"]*\bmodal-backdrop\b[^"]*"[^>]*>/g);
      for (const m of matches) {
        if (!m[0].includes("use:escapeClose")) {
          missing.push(`${file}: ${m[0]}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});
