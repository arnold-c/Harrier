<script lang="ts">
  // Activities tab: the list on the left, the selected activity's pages on
  // the right (Summary, Plots, Laps, Sets, Map, plus user pages).
  import { onMount } from "svelte";
  import { onActions } from "../../app/actions";
  import SplitView from "../../layout/SplitView.svelte";
  import { activityDetail, selectedActivity } from "../../state/context";
  import MergePicker from "../merge/MergePicker.svelte";
  import ActivityList from "./ActivityList.svelte";
  import ActivityPane from "./ActivityPane.svelte";
  import TodayPanel from "../plan/TodayPanel.svelte";

  let merging = $state(false);

  onMount(() => onActions({ "activity-merge": () => (merging = $activityDetail !== null) }));
</script>

<div class="activities-wrap">
  <TodayPanel />
  <div class="activities-body">
    <SplitView name="activities" width={320}>
      {#snippet side()}<ActivityList />{/snippet}
      {#if $selectedActivity !== null}
        <ActivityPane id={$selectedActivity} onremoved={() => selectedActivity.set(null)}>
          {#snippet actions()}
            <button onclick={() => (merging = true)} title="Stack with recordings of the same session, or extend with its other parts">Merge…</button>
          {/snippet}
        </ActivityPane>
      {:else}
        <section class="main"><p class="muted">Select an activity.</p></section>
      {/if}
    </SplitView>
  </div>
</div>

{#if merging && $activityDetail}
  <MergePicker activity={$activityDetail.activity} onclose={() => (merging = false)} />
{/if}

<style>
  .activities-wrap {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .activities-body {
    flex: 1;
    min-height: 0;
  }
  .main {
    flex: 1;
    min-width: 0;
  }
</style>
