<script lang="ts">
  // Play, pause, speed and a scrubber for a replay clock.
  import { onMount } from "svelte";
  import { onActions } from "../app/actions";
  import { RATES } from "../lib/clock";
  import type { ReplayClock } from "../lib/clock";
  import { duration } from "../lib/format";

  let { clock, onstop }: { clock: ReplayClock; onstop?: () => void } = $props();

  onMount(() => onActions({ "replay-toggle": () => clock.toggle() }));
</script>

<div class="replay">
  <div class="row">
    <button onclick={() => clock.toggle()} disabled={$clock.total <= 0}>{$clock.playing ? "Pause" : "Play"}</button>
    <select value={$clock.rate} onchange={(e) => clock.setRate(Number(e.currentTarget.value))} title="Replay speed">
      {#each RATES as r (r)}<option value={r}>{r}×</option>{/each}
    </select>
    <span class="muted time">{duration($clock.t)} / {duration($clock.total)}</span>
    {#if onstop}<button onclick={onstop} title="Stop the replay">✕</button>{/if}
  </div>
  <input
    type="range"
    min="0"
    max={$clock.total}
    step="0.1"
    value={$clock.t}
    oninput={(e) => clock.seek(Number(e.currentTarget.value))}
    title="Seek"
  />
</div>

<style>
  .replay {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .row {
    flex-wrap: wrap;
  }
  .time {
    font-variant-numeric: tabular-nums;
  }
  input[type="range"] {
    width: 100%;
  }
</style>
