<script lang="ts">
  // Colours of streams, one picker each: in a colour theme for every plot,
  // and in a plot tile's settings for the streams it shows. A stream without a
  // colour of its own shows `fallback`'s; Reset goes back to it.
  import type { StreamKey } from "../api/bindings";
  import { streamLabel } from "../charts/util";
  import { toHex } from "../lib/themes";
  import { withStreamColour } from "../lib/stream-colours";

  let {
    keys,
    value,
    fallback,
    onchange,
    onpreview,
  }: {
    keys: readonly StreamKey[];
    value: Record<string, string>;
    fallback: (key: StreamKey) => string;
    onchange: (next: Record<string, string>) => void;
    /** Shows a colour while its picker moves; saving waits for onchange. */
    onpreview?: (next: Record<string, string>) => void;
  } = $props();

  const read = (e: Event) => (e.target as HTMLInputElement).value;
</script>

<div class="colours">
  {#each keys as key (key)}
    <label class="stream">
      <input
        type="color"
        aria-label={`${streamLabel(key)} colour`}
        value={toHex(value[key] ?? fallback(key))}
        oninput={(e) => onpreview?.(withStreamColour(value, key, read(e)))}
        onchange={(e) => onchange(withStreamColour(value, key, read(e)))}
      />
      <span class="grow">{streamLabel(key)}</span>
      {#if value[key]}
        <button type="button" title="Back to the usual colour" onclick={() => onchange(withStreamColour(value, key, null))}>Reset</button>
      {/if}
    </label>
  {:else}
    <p class="muted">No streams.</p>
  {/each}
</div>

<style>
  .colours {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 4px 12px;
  }
  .stream {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .stream button {
    padding: 0 6px;
    font-size: calc(11px * var(--font-scale, 1));
  }
  input[type="color"] {
    width: 30px;
    height: 22px;
    padding: 0 2px;
  }
</style>
