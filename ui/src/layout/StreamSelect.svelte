<script lang="ts">
  // A dropdown of streams, channels then fields from the file, that reports
  // the one picked and goes back to its placeholder.
  import type { StreamKey } from "../api/bindings";
  import { optionLabel } from "./stream-panels";
  import type { StreamOption } from "./stream-panels";

  let { options, placeholder, label, onpick }: { options: StreamOption[]; placeholder: string; label: string; onpick: (key: StreamKey) => void } = $props();

  const channels = $derived(options.filter((o) => !o.field));
  const fields = $derived(options.filter((o) => o.field));

  function picked(e: Event) {
    const select = e.target as HTMLSelectElement;
    if (select.value) onpick(select.value);
    select.value = "";
  }
</script>

<select aria-label={label} onchange={picked}>
  <option value="">{placeholder}</option>
  {#if channels.length}
    <optgroup label="Channels">
      {#each channels as o (o.key)}<option value={o.key}>{optionLabel(o)}</option>{/each}
    </optgroup>
  {/if}
  {#if fields.length}
    <optgroup label="From the file">
      {#each fields as o (o.key)}<option value={o.key}>{optionLabel(o)}</option>{/each}
    </optgroup>
  {/if}
</select>
