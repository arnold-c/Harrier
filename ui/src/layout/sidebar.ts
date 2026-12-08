// Sidebar width and collapsed state, remembered per view on this computer.

export type SidebarState = { width: number; collapsed: boolean };

const key = (name: string) => `harrier.sidebar.${name}`;

/** A width within `min` and `max`, and leaving at least 40% of the window for the content. */
export function clampWidth(width: number, min: number, max: number, windowWidth: number): number {
  return Math.round(Math.max(min, Math.min(width, max, windowWidth * 0.6)));
}

export function loadSidebar(name: string, storage: Storage | undefined = globalThis.localStorage): SidebarState | null {
  try {
    const v = JSON.parse(storage?.getItem(key(name)) ?? "null");
    return v && typeof v.width === "number" && typeof v.collapsed === "boolean" ? { width: v.width, collapsed: v.collapsed } : null;
  } catch {
    return null;
  }
}

export function saveSidebar(name: string, state: SidebarState, storage: Storage | undefined = globalThis.localStorage): void {
  try {
    storage?.setItem(key(name), JSON.stringify(state));
  } catch {
    // Not remembering the sidebar is harmless.
  }
}
