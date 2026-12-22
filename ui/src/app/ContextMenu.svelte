<script lang="ts">
  // A menu at the pointer, such as a list's right-click menu. It moves to
  // the document's body, so a tile's overflow or transform cannot clip it,
  // and stays inside the window. A click or right-click outside closes it,
  // as does Escape. Items are buttons (or labels holding a checkbox) with
  // role="menuitem"; an <hr> separates groups and `.danger` marks
  // destructive items.
  import type { Snippet } from "svelte";
  import { escapeClose } from "../lib/escape";

  let { x, y, onclose, label, children }: { x: number; y: number; onclose: () => void; label?: string; children: Snippet } = $props();

  let width = $state(0);
  let height = $state(0);
  const MARGIN = 4;

  /** Measures the menu once it is shown; its items do not change size while it is open. */
  function measure(node: HTMLElement) {
    width = node.offsetWidth;
    height = node.offsetHeight;
  }
  const left = $derived(Math.max(MARGIN, Math.min(x, window.innerWidth - width - MARGIN)));
  const top = $derived(Math.max(MARGIN, Math.min(y, window.innerHeight - height - MARGIN)));

  function toBody(node: HTMLElement) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  function dismiss(e: MouseEvent) {
    e.preventDefault();
    onclose();
  }
</script>

<div class="context-root" use:toBody>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="catcher" onclick={dismiss} oncontextmenu={dismiss}></div>
  <div
    class="context-menu panel"
    role="menu"
    aria-label={label}
    tabindex="-1"
    style:left="{left}px"
    style:top="{top}px"
    use:measure
    use:escapeClose={onclose}
    oncontextmenu={(e) => e.preventDefault()}
  >
    {@render children()}
  </div>
</div>

<style>
  .catcher {
    position: fixed;
    inset: 0;
    z-index: 60;
  }
  .context-menu {
    position: fixed;
    z-index: 61;
    display: flex;
    flex-direction: column;
    min-width: 180px;
    max-height: calc(100vh - 8px);
    overflow: auto;
    padding: 4px;
    box-shadow: 0 4px 16px rgb(0 0 0 / 0.25);
  }
  .context-menu :global(:is(button, label)) {
    display: flex;
    align-items: center;
    gap: 6px;
    text-align: left;
    border: none;
    background: none;
    padding: 4px 8px;
    white-space: nowrap;
  }
  .context-menu :global(:is(button, label):not(:disabled):hover) {
    background: var(--selection);
  }
  .context-menu :global(hr) {
    width: 100%;
    margin: 3px 0;
    border: none;
    border-top: 1px solid var(--border);
  }
</style>
