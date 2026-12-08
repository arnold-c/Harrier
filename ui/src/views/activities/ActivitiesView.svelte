<script lang="ts">
  // Activities tab: the list on the left, the selected activity's pages on
  // the right (Summary, Plots, Laps, Sets, Map, plus user pages).
  import SplitView from "../../layout/SplitView.svelte";
  import { selectedActivity } from "../../state/context";
  import ActivityList from "./ActivityList.svelte";
  import ActivityPane from "./ActivityPane.svelte";
</script>

<SplitView name="activities" width={320}>
  {#snippet side()}<ActivityList />{/snippet}
  {#if $selectedActivity !== null}
    <ActivityPane id={$selectedActivity} onremoved={() => selectedActivity.set(null)} />
  {:else}
    <section class="main"><p class="muted">Select an activity.</p></section>
  {/if}
</SplitView>

<style>
  .main {
    flex: 1;
    min-width: 0;
  }
</style>
