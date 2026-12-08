<script lang="ts">
  // Chooses what each panel of an activity plot shows. On an activity page
  // it offers every stream the activity has, fields read from its file
  // (running dynamics, Connect IQ data such as Stryd's) included.
  import { onMount } from "svelte";
  import type { StreamKey } from "../api/bindings";
  import type { ChartContext } from "../charts/types";
  import { streamDisplay, streamLabel } from "../charts/util";
  import {
    DEFAULT_OPTIONS,
    addToPanel,
    movePanel,
    removeFromPanel,
    removePanel,
    showAll,
    streamOptions,
    unshown,
  } from "./stream-panels";
  import type { StreamOption } from "./stream-panels";

  let { value, onchange, ctx }: { value: unknown; onchange: (v: StreamKey[][]) => void; ctx?: ChartContext } = $props();

  const panels = $derived(Array.isArray(value) ? (value.filter(Array.isArray) as StreamKey[][]) : []);
  let options = $state<StreamOption[]>(DEFAULT_OPTIONS);
  let fromActivity = $state(false);
  const hidden = $derived(unshown(panels, options));

  onMount(async () => {
    if (!ctx?.activity) return;
    const [info] = await ctx.fetch([{ kind: "stream-info", activity: ctx.activity.id }]);
    if (info?.kind !== "stream-info") return;
    options = streamOptions(info.channels, info.fields);
    fromActivity = true;
  });

  function label(o: StreamOption): string {
    const unit = o.field ? streamDisplay(o.key, "metric", false, o.unit).unit : "";
    return unit ? `${streamLabel(o.key)} (${unit})` : streamLabel(o.key);
  }

  /** Calls `then` with the chosen key and resets the select. */
  function picked(e: Event, then: (key: StreamKey) => void) {
    const select = e.target as HTMLSelectElement;
    if (select.value) then(select.value);
    select.value = "";
  }
</script>

{#snippet choices(list: StreamOption[])}
  {@const channels = list.filter((o) => !o.field)}
  {@const fields = list.filter((o) => o.field)}
  {#if channels.length}
    <optgroup label="Channels">
      {#each channels as o (o.key)}<option value={o.key}>{label(o)}</option>{/each}
    </optgroup>
  {/if}
  {#if fields.length}
    <optgroup label="From the file">
      {#each fields as o (o.key)}<option value={o.key}>{label(o)}</option>{/each}
    </optgroup>
  {/if}
{/snippet}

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
      <select aria-label="Add to panel {i + 1}" onchange={(e) => picked(e, (k) => onchange(addToPanel(panels, i, k)))}>
        <option value="">Add…</option>
        {@render choices(options.filter((o) => !group.includes(o.key)))}
      </select>
      <button title="Move up" disabled={i === 0} onclick={() => onchange(movePanel(panels, i, -1))}>↑</button>
      <button title="Move down" disabled={i === panels.length - 1} onclick={() => onchange(movePanel(panels, i, 1))}>↓</button>
      <button title="Remove the panel" onclick={() => onchange(removePanel(panels, i))}>×</button>
    </div>
  {/each}
  <div class="row">
    <select aria-label="New panel" onchange={(e) => picked(e, (k) => onchange([...panels, [k]]))}>
      <option value="">New panel…</option>
      {@render choices(hidden)}
    </select>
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
