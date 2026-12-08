<script lang="ts">
  // A sidebar beside the main content. Drag the divider to resize the
  // sidebar, drag it to the left edge or use the button (or Enter on the
  // focused divider) to collapse and expand it. The width and whether it is
  // collapsed are remembered per `name`. A collapsed sidebar stays mounted,
  // so its search and filters survive.
  import { onMount, untrack } from "svelte";
  import type { Snippet } from "svelte";
  import { onActions } from "../app/actions";
  import { clampWidth, loadSidebar, saveSidebar } from "./sidebar";

  let {
    name,
    width: initial,
    min = 200,
    max = 640,
    side,
    children,
  }: { name: string; width: number; min?: number; max?: number; side: Snippet; children: Snippet } = $props();

  // Read once: the remembered state, else the view's default width.
  const saved = untrack(() => loadSidebar(name) ?? { width: initial, collapsed: false });
  let width = $state(saved.width);
  let collapsed = $state(saved.collapsed);
  let drag: { x: number; width: number } | null = null;

  const limit = (w: number) => clampWidth(w, min, max, window.innerWidth);
  const save = () => saveSidebar(name, { width, collapsed });

  function toggle() {
    collapsed = !collapsed;
    save();
  }

  onMount(() => onActions({ "sidebar-toggle": toggle }));

  function down(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    drag = { x: e.clientX, width: collapsed ? 0 : width };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    const raw = drag.width + e.clientX - drag.x;
    // Dragging well past the minimum folds the sidebar away.
    collapsed = raw < min / 2;
    if (!collapsed) width = limit(raw);
  }

  function up() {
    if (!drag) return;
    drag = null;
    save();
  }

  function key(e: KeyboardEvent) {
    if (e.key === "Enter" || e.key === " ") toggle();
    else if (!collapsed && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      width = limit(width + (e.key === "ArrowLeft" ? -16 : 16));
      save();
    } else return;
    e.preventDefault();
  }
</script>

<div class="split" style:grid-template-columns={collapsed ? "0 12px minmax(0, 1fr)" : `${width}px 12px minmax(0, 1fr)`}>
  <aside class="panel" class:collapsed>{@render side()}</aside>
  <!-- A focusable separator is the ARIA window splitter, an interactive widget. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="divider"
    class:collapsed
    role="separator"
    aria-orientation="vertical"
    aria-valuenow={collapsed ? 0 : width}
    aria-valuemin={min}
    aria-valuemax={max}
    tabindex="0"
    title="Drag to resize the sidebar"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onkeydown={key}
  >
    <button class="toggle" onclick={toggle} title={collapsed ? "Show the sidebar" : "Hide the sidebar"} aria-expanded={!collapsed}>
      {collapsed ? "›" : "‹"}
    </button>
  </div>
  <div class="content">{@render children()}</div>
</div>

<style>
  .split {
    display: grid;
    height: 100%;
    min-height: 0;
    padding: 8px;
  }
  aside {
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  aside.collapsed {
    visibility: hidden;
    border: none;
  }
  .divider {
    position: relative;
    cursor: col-resize;
    outline: none;
    touch-action: none;
  }
  .divider::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 5px;
    width: 2px;
    border-radius: 1px;
  }
  .divider:hover::after,
  .divider:focus-visible::after {
    background: var(--accent);
  }
  .toggle {
    position: absolute;
    top: 6px;
    left: 0;
    z-index: 1;
    width: 12px;
    height: 32px;
    padding: 0;
    border-radius: 4px;
    font-size: calc(11px * var(--font-scale, 1));
    line-height: 1;
    color: var(--muted);
  }
  .content {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
</style>
