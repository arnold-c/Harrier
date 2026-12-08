<script lang="ts">
  // A chart script's colour setting: automatic (each stream's own colour),
  // one colour from a colour picker, or by a stream of the activity, from a
  // low to a high colour (viridis unless both are chosen).
  import { onMount } from "svelte";
  import * as d3 from "d3";
  import type { ChartContext } from "../charts/types";
  import { paintValue } from "../scripts/runtime.js";
  import type { Paint } from "../scripts/runtime.js";
  import StreamSelect from "./StreamSelect.svelte";
  import { DEFAULT_OPTIONS, loadStreamOptions } from "./stream-panels";
  import type { StreamOption } from "./stream-panels";

  let { value, onchange, ctx, label }: { value: unknown; onchange: (v: Paint) => void; ctx?: ChartContext; label: string } = $props();

  /** Viridis's ends, the colours a new low–high range starts from. */
  const LOW = "#440154";
  const HIGH = "#fde725";

  const paint = $derived(paintValue(value));
  const mode = $derived(paint.colour ? "colour" : paint.stream ? "stream" : "auto");
  let options = $state<StreamOption[]>(DEFAULT_OPTIONS);

  onMount(async () => {
    options = (await loadStreamOptions(ctx, true)) ?? DEFAULT_OPTIONS;
  });

  /** A colour input needs #rrggbb; names and rgb() are converted. */
  const hex = (c: string | undefined, fallback: string) => d3.color(c ?? "")?.formatHex() ?? fallback;

  function setMode(next: string) {
    if (next === "colour") onchange({ colour: hex(paint.colour, "#8e44ad") });
    else if (next === "stream") onchange({ stream: paint.stream ?? options[0]?.key ?? "hr" });
    else onchange({});
  }

  const read = (e: Event) => (e.target as HTMLInputElement).value;
</script>

<span class="colour-setting">
  <select aria-label={label} value={mode} onchange={(e) => setMode((e.target as HTMLSelectElement).value)}>
    <option value="auto">Automatic</option>
    <option value="colour">Colour</option>
    <option value="stream">By stream</option>
  </select>
  {#if mode === "colour"}
    <input type="color" aria-label={`${label} colour`} value={hex(paint.colour, "#8e44ad")} onchange={(e) => onchange({ colour: read(e) })} />
  {:else if mode === "stream"}
    <StreamSelect {options} value={paint.stream} placeholder="Stream…" label={`${label} stream`} onpick={(k) => onchange({ ...paint, stream: k })} />
    <input
      type="color"
      title="Colour of the lowest values"
      aria-label={`${label} low colour`}
      value={hex(paint.low, LOW)}
      onchange={(e) => onchange({ ...paint, low: read(e), high: paint.high ?? HIGH })}
    />
    <input
      type="color"
      title="Colour of the highest values"
      aria-label={`${label} high colour`}
      value={hex(paint.high, HIGH)}
      onchange={(e) => onchange({ ...paint, low: paint.low ?? LOW, high: read(e) })}
    />
    {#if paint.low}
      <button title="Back to the viridis colours" onclick={() => onchange({ stream: paint.stream })}>Reset</button>
    {/if}
  {/if}
</span>

<style>
  .colour-setting {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  input[type="color"] {
    width: 36px;
    height: 24px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: none;
  }
</style>
