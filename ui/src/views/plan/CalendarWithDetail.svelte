<script lang="ts">
  // A plan calendar with a tile to its right showing what was clicked,
  // or a hint while nothing is.
  import type { Snippet } from "svelte";

  let {
    open,
    hint = "Click a workout to see it.",
    calendar,
    detail,
  }: { open: boolean; hint?: string; calendar: Snippet; detail: Snippet } = $props();
</script>

<div class="calendar-row" class:with-detail={open}>
  {@render calendar()}
  {#if open}
    <div class="detail-col">{@render detail()}</div>
  {:else}
    <p class="muted hint">{hint}</p>
  {/if}
</div>

<style>
  .calendar-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    align-items: start;
  }
  .calendar-row.with-detail {
    grid-template-columns: minmax(0, 2.2fr) minmax(260px, 1fr);
  }
  .hint {
    margin: 0;
  }
  .detail-col {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
  }
</style>
