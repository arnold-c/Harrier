<script lang="ts">
  // Capacity forecast under the planned workouts on the calendar and, while
  // a plan or template is edited, its workouts in place of the plan's own:
  // what capacity would do with the plan saved. Follows the draft as it
  // changes.
  import { onDestroy } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { CapacitySeries, PlanSpec } from "../../api/bindings";
  import { dataVersion } from "../../state/context";
  import CapacityPicker from "./CapacityPicker.svelte";
  import ForecastChart from "./ForecastChart.svelte";
  import { selectedCapacity } from "./capacity";

  let {
    spec = null,
    start = null,
    replacing = null,
    note,
  }: {
    spec?: PlanSpec | null;
    start?: string | null;
    /** The saved plan the draft replaces. */
    replacing?: number | null;
    note: string;
  } = $props();

  let series = $state<CapacitySeries | null>(null);
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(timer));

  $effect(() => {
    void $dataVersion;
    const args = [$selectedCapacity, spec ? ($state.snapshot(spec) as PlanSpec) : null, start, replacing] as const;
    if (!inTauri()) return;
    clearTimeout(timer);
    timer = setTimeout(() => {
      api
        .capacitiesForPlan(...args)
        .then((s) => {
          series = s;
          error = null;
        })
        .catch((e) => (error = errorMessage(e)));
    }, 400);
  });
</script>

<section class="forecast">
  <div class="row">
    <h4 class="grow">Capacity forecast (mean ± 80% range)</h4>
    <CapacityPicker />
  </div>
  <p class="muted">{note}</p>
  {#if error}<p class="error">{error}</p>{/if}
  <ForecastChart {series} />
</section>

<style>
  .forecast {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 10px 12px;
  }
  h4 {
    margin: 0;
    font-size: 0.9rem;
  }
  p {
    margin: 2px 0 6px;
  }
</style>
