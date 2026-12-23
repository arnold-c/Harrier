<script lang="ts">
  // Activities tab: the list on the left, the selected activity's pages on
  // the right (Summary, Plots, Laps, Sets, Map, plus user pages). A group's
  // combined activity shows like any other, with its group's actions. A
  // merged activity lists the activities it was merged from, which show
  // here too, hidden from the list, until the merge is undone.
  import { onMount } from "svelte";
  import { onActions } from "../../app/actions";
  import SplitView from "../../layout/SplitView.svelte";
  import { notify } from "../../lib/ask";
  import { groupOf, planGrouping } from "../../lib/groups";
  import type { GroupView } from "../../api/client";
  import { activityDetail, pickedActivities, selectedActivity } from "../../state/context";
  import { groups } from "../../state/groups";
  import GroupDialog from "../groups/GroupDialog.svelte";
  import MergedFromDialog from "../merge/MergedFromDialog.svelte";
  import MergePicker from "../merge/MergePicker.svelte";
  import ActivityList from "./ActivityList.svelte";
  import ActivityPane from "./ActivityPane.svelte";

  let merging = $state(false);
  let showingParts = $state(false);
  /** The group dialog's group to edit, if any, and the activities to add. */
  let grouping = $state<{ existing: GroupView | null; add: number[] } | null>(null);

  /** The group the shown activity is in, or is the combined activity of. */
  const group = $derived(groupOf($groups, $selectedActivity));
  const isCombined = $derived(group !== null && group.group.combined_id === $selectedActivity);
  const pickedCount = $derived($pickedActivities.length);
  /** The shown activity's detail, once it has loaded. */
  const detail = $derived($activityDetail?.activity.id === $selectedActivity ? $activityDetail : null);
  /** The merged activity the shown one is hidden for, if it is. */
  const hiddenFor = $derived(detail?.merged_into ?? null);
  const mergedFrom = $derived(detail?.merged_from ?? []);

  /** Groups the activities picked in the list, else the shown one with others. */
  function startGrouping() {
    if ($activityDetail === null || $selectedActivity === null) return;
    const ids = pickedCount > 0 ? $pickedActivities : [$selectedActivity];
    const plan = planGrouping(ids, $groups);
    if ("error" in plan) {
      notify(plan.error);
      return;
    }
    grouping = plan;
  }

  onMount(() =>
    onActions({
      "activity-merge": () => (merging = $activityDetail !== null && !isCombined && hiddenFor === null),
      "activity-group": startGrouping,
    }),
  );
</script>

<div class="activities-wrap">
  <div class="activities-body">
    <SplitView name="activities" width={320}>
      {#snippet side()}<ActivityList />{/snippet}
      {#if $selectedActivity !== null}
        <ActivityPane id={$selectedActivity} deletable={!isCombined && hiddenFor === null} onremoved={() => selectedActivity.set(null)}>
          {#snippet actions()}
            {#if hiddenFor !== null}
              {@const merge = hiddenFor}
              <span class="chip hidden-chip" title="Hidden from the lists until the merge is undone">merged</span>
              <button onclick={() => selectedActivity.set(merge)} title="Show the activity this one was merged into">Back to the merge</button>
            {:else}
            {#if mergedFrom.length > 0}
              <button onclick={() => (showingParts = true)} title="The activities this one was merged from, and undoing the merge">Merged from {mergedFrom.length}…</button>
            {/if}
            {#if group && !isCombined && group.group.combined_id !== null}
              {@const combined = group.group.combined_id}
              <button onclick={() => selectedActivity.set(combined)} title="Show the whole session">Part of {group.group.name}</button>
            {/if}
            {#if pickedCount > 1}
              <button onclick={startGrouping} title="Group the activities picked in the list">Group {pickedCount}…</button>
            {:else if group}
              <button onclick={startGrouping} title="Rename the group, reorder its parts, or time its transitions">Edit group…</button>
            {:else}
              <button onclick={startGrouping} title="Group with the other parts of one session, such as a triathlon's legs and transitions">Group…</button>
            {/if}
            {#if !isCombined}
              <button onclick={() => (merging = true)} title="Stack with recordings of the same session, or extend with its other parts">Merge…</button>
            {/if}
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

{#if showingParts && detail}
  <MergedFromDialog merged={detail.activity} parts={mergedFrom} verdict={detail.merge_verdict} onclose={() => (showingParts = false)} />
{/if}

{#if grouping && $activityDetail}
  <GroupDialog activity={$activityDetail.activity} existing={grouping.existing} ids={grouping.add} onclose={() => (grouping = null)} />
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
  .hidden-chip {
    background: var(--muted);
  }
</style>
