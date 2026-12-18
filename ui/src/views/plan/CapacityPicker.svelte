<script lang="ts">
  // Chooses the capacity the Plan tab's forecasts show.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { CapacityRecord } from "../../api/bindings";
  import { selectedCapacity } from "./capacity";

  let capacities = $state<CapacityRecord[]>([]);
  let error = $state<string | null>(null);

  $effect(() => {
    if (!inTauri()) return;
    api
      .capacitiesList()
      .then((c) => (capacities = c))
      .catch((e) => (error = errorMessage(e)));
  });
</script>

<label>
  Capacity:
  <select bind:value={$selectedCapacity}>
    {#each capacities as cap (cap.key)}
      <option value={cap.key}>{cap.name} ({cap.unit})</option>
    {/each}
  </select>
</label>
{#if error}<span class="error">{error}</span>{/if}
