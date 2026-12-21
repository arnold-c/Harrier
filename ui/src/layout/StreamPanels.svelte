<script lang="ts">
  // Chooses what each panel of an activity plot shows. On an activity page
  // it offers every stream the activity has, fields read from its file
  // (running dynamics, Connect IQ data such as Stryd's) included.
  import { onMount } from "svelte";
  import type { StreamKey } from "../api/bindings";
  import type { ChartContext } from "../charts/types";
  import { streamLabel } from "../charts/util";
  import StreamSelect from "./StreamSelect.svelte";
  import {
    DEFAULT_OPTIONS,
    addToPanel,
    loadStreamOptions,
    movePanel,
    removeFromPanel,
    removePanel,
    showAll,
    unshown,
    withPaceOptions,
  } from "./stream-panels";
  import type { StreamOption } from "./stream-panels";

  let { value, onchange, ctx }: { value: unknown; onchange: (v: StreamKey[][]) => void; ctx?: ChartContext } = $props();

  const panels = $derived(Array.isArray(value) ? (value.filter(Array.isArray) as StreamKey[][]) : []);
  let options = $state<StreamOption[]>(withPaceOptions(DEFAULT_OPTIONS));
  let fromActivity = $state(false);
  const hidden = $derived(unshown(panels, options));

  onMount(async () => {
    const loaded = await loadStreamOptions(ctx);
    if (!loaded) return;
    options = withPaceOptions(loaded);
    fromActivity = true;
  });
</script>

<div class="panels">
  {#each panels as group, i (i)}
    <div class="row group">
      <span class="grow keys">
        {#each group as key (key)}
          <span class="key">
            {streamLabel(key)}
            <button class="x" title="Remove from the panel" onclick={() => onchange(removeFromPanel(panels, i, key))}>×</button>
          </span>
        {/each}
      </span>
      <StreamSelect
        options={options.filter((o) => !group.includes(o.key))}
        placeholder="Add…"
        label="Add to panel {i + 1}"
        onpick={(k) => onchange(addToPanel(panels, i, k))}
      />
      <button title="Move up" disabled={i === 0} onclick={() => onchange(movePanel(panels, i, -1))}>↑</button>
      <button title="Move down" disabled={i === panels.length - 1} onclick={() => onchange(movePanel(panels, i, 1))}>↓</button>
      <button title="Remove the panel" onclick={() => onchange(removePanel(panels, i))}>×</button>
    </div>
  {/each}
  <div class="row">
    <StreamSelect options={hidden} placeholder="New panel…" label="New panel" onpick={(k) => onchange([...panels, [k]])} />
    {#if hidden.length > 0}
      <button title="A panel for every stream not shown yet" onclick={() => onchange(showAll(panels, options))}>
        Show all ({hidden.length} more)
      </button>
    {/if}
  </div>
  {#if !fromActivity}
    <p class="muted note">Open this page on an activity to choose from every field its file has.</p>
  {/if}
</div>

<style>
  .panels {
    display: grid;
    gap: 6px;
  }
  .keys {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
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
  .note {
    margin: 0;
  }
</style>
