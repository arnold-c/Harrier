// Closes the topmost open popup when the user presses Escape.
//
// Each popup attaches `use:escapeClose={close}` to its fixed backdrop or
// dialog element. Because the listener lives on `window`, Escape works even
// when focus has not moved inside the popup (or dropped back to `body` after
// a nested dialog closed). When several popups are open at once, only the
// topmost visible, non-inert one closes.

type Entry = {
  node: HTMLElement;
  close: () => void;
  order: number;
};

let seq = 0;
let entries: Entry[] = [];
let listening = false;

function zIndexOf(node: HTMLElement): number {
  const z = Number.parseInt(getComputedStyle(node).zIndex, 10);
  return Number.isFinite(z) ? z : 0;
}

function isActive(node: HTMLElement): boolean {
  return node.isConnected && !node.closest("[hidden], [inert]");
}

function topmost(): Entry | null {
  let best: Entry | null = null;
  let bestZ = -Infinity;
  for (const entry of entries) {
    if (!isActive(entry.node)) continue;
    const z = zIndexOf(entry.node);
    if (!best || z > bestZ || (z === bestZ && entry.order > best.order)) {
      best = entry;
      bestZ = z;
    }
  }
  return best;
}

/** Whether a popup is open that Escape would close. */
export function popupOpen(): boolean {
  return topmost() !== null;
}

function onKeydown(e: KeyboardEvent): void {
  if (e.defaultPrevented || e.isComposing) return;
  if (e.key !== "Escape" || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return;
  const top = topmost();
  if (!top) return;
  e.preventDefault();
  top.close();
}

function syncListener(): void {
  if (typeof window === "undefined") return;
  if (entries.length > 0 && !listening) {
    window.addEventListener("keydown", onKeydown);
    listening = true;
  } else if (entries.length === 0 && listening) {
    window.removeEventListener("keydown", onKeydown);
    listening = false;
  }
}

/**
 * Svelte action for popups and modals: pressing Escape invokes `close` when
 * this popup is the topmost visible, non-inert one.
 */
export function escapeClose(node: HTMLElement, close: () => void): { update(next: () => void): void; destroy(): void } {
  const entry: Entry = { node, close, order: ++seq };
  entries.push(entry);
  syncListener();
  return {
    update(next: () => void) {
      entry.close = next;
    },
    destroy() {
      entries = entries.filter((e) => e !== entry);
      syncListener();
    },
  };
}
