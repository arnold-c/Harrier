<script lang="ts">
  // A dropdown of streams, channels then fields from the file. Without a
  // `value` it reports the one picked and goes back to its placeholder;
  // with one, it shows it as chosen.
  import type { StreamKey } from "../api/bindings";
  import { optionLabel } from "./stream-panels";
  import type { StreamOption } from "./stream-panels";

  let {
    options,
    placeholder,
    label,
    onpick,
    value,
  }: { options: StreamOption[]; placeholder: string; label: string; onpick: (key: StreamKey) => void; value?: StreamKey } = $props();

  // A chosen stream this activity lacks is still listed, so it shows.
  const listed = $derived(value && !options.some((o) => o.key === value) ? [...options, { key: value, field: true, unit: null }] : options);
  const channels = $derived(listed.filter((o) => !o.field));
  const fields = $derived(listed.filter((o) => o.field));

  function picked(e: Event) {
    const select = e.target as HTMLSelectElement;
    if (select.value) onpick(select.value);
    if (value === undefined) select.value = "";
  }
</script>

<select aria-label={label} value={value ?? ""} onchange={picked}>
  <option value="" disabled={value !== undefined}>{placeholder}</option>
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
