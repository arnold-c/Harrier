<script lang="ts">
  // Chooses any number of streams for one group of a chart script (x, y,
  // z, ...), from those the activity has, fields from its file included.
  import { onMount } from "svelte";
  import type { StreamKey } from "../api/bindings";
  import type { ChartContext } from "../charts/types";
  import { streamLabel } from "../charts/util";
  import StreamSelect from "./StreamSelect.svelte";
  import { DEFAULT_OPTIONS, loadStreamOptions } from "./stream-panels";
  import type { StreamOption } from "./stream-panels";

  let { value, onchange, ctx, label }: { value: unknown; onchange: (v: StreamKey[]) => void; ctx?: ChartContext; label: string } = $props();

  const keys = $derived((Array.isArray(value) ? value : typeof value === "string" ? [value] : []).filter((k): k is string => typeof k === "string"));
  let options = $state<StreamOption[]>(DEFAULT_OPTIONS);

  onMount(async () => {
    options = (await loadStreamOptions(ctx, true)) ?? DEFAULT_OPTIONS;
  });
</script>

<span class="picker">
  {#each keys as key (key)}
    <span class="key">
      {streamLabel(key)}
      <button class="x" title="Remove" onclick={() => onchange(keys.filter((k) => k !== key))}>×</button>
    </span>
  {/each}
  <StreamSelect
    options={options.filter((o) => !keys.includes(o.key))}
    placeholder={keys.length ? "Add…" : "Choose…"}
    label={`Add a stream to ${label}`}
    onpick={(k) => onchange([...keys, k])}
  />
</span>

<style>
  .picker {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    align-items: center;
  }
  .key {
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0 0 0 6px;
    white-space: nowrap;
  }
  .x {
    border: none;
    background: none;
    padding: 0 4px;
    cursor: pointer;
  }
</style>
