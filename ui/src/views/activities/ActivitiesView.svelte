<script lang="ts">
  // Activities tab: the list on the left, the selected activity's pages on
  // the right (Summary, Plots, Laps, Sets, Map, plus user pages). A group's
  // combined activity shows like any other, with its group's actions.
  import { onMount } from "svelte";
  import { onActions } from "../../app/actions";
  import SplitView from "../../layout/SplitView.svelte";
  import { groupOf } from "../../lib/groups";
  import { activityDetail, selectedActivity } from "../../state/context";
  import { groups } from "../../state/groups";
  import GroupDialog from "../groups/GroupDialog.svelte";
  import MergePicker from "../merge/MergePicker.svelte";
  import ActivityList from "./ActivityList.svelte";
  import ActivityPane from "./ActivityPane.svelte";
  import TodayPanel from "../plan/TodayPanel.svelte";

  let merging = $state(false);
  let grouping = $state(false);

  /** The group the shown activity is in, or is the combined activity of. */
  const group = $derived(groupOf($groups, $selectedActivity));
  const isCombined = $derived(group !== null && group.group.combined_id === $selectedActivity);

  onMount(() =>
    onActions({
      "activity-merge": () => (merging = $activityDetail !== null && !isCombined),
      "activity-group": () => (grouping = $activityDetail !== null),
    }),
  );
</script>

<div class="activities-wrap">
  <TodayPanel />
  <div class="activities-body">
    <SplitView name="activities" width={320}>
      {#snippet side()}<ActivityList />{/snippet}
      {#if $selectedActivity !== null}
        <ActivityPane id={$selectedActivity} deletable={!isCombined} onremoved={() => selectedActivity.set(null)}>
          {#snippet actions()}
            {#if group && !isCombined && group.group.combined_id !== null}
              {@const combined = group.group.combined_id}
              <button onclick={() => selectedActivity.set(combined)} title="Show the whole session">Part of {group.group.name}</button>
            {/if}
            {#if group}
              <button onclick={() => (grouping = true)} title="Rename the group, reorder its parts, or time its transitions">Edit group…</button>
            {:else}
              <button onclick={() => (grouping = true)} title="Group with the other parts of one session, such as a triathlon's legs and transitions">Group…</button>
            {/if}
            {#if !isCombined}
              <button onclick={() => (merging = true)} title="Stack with recordings of the same session, or extend with its other parts">Merge…</button>
            {/if}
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

{#if grouping && $activityDetail}
  <GroupDialog activity={$activityDetail.activity} existing={group} onclose={() => (grouping = false)} />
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
