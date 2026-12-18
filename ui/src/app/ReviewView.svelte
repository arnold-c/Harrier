<script lang="ts">
  // Full-screen review: the chosen new activities in a list beside the
  // regular activity pages, to check and edit each in context before
  // accepting or skipping it.
  import { onMount } from "svelte";
  import { errorMessage } from "../api/client";
  import { activityTime, duration } from "../lib/format";
  import { activitySportColour } from "../lib/sports.svelte";
  import { tidyLabel } from "../lib/merge";
  import SplitView from "../layout/SplitView.svelte";
  import ActivityPane from "../views/activities/ActivityPane.svelte";
  import { onActions } from "./actions";
  import { MERGE_CTA_LABEL, acceptStaged, closeFullScreen, mergeLabels, openDuplicateMerge, skipStaged, staged } from "./review";

  let { ids }: { ids: number[] } = $props();

  // The chosen activities still waiting, in list order.
  const waiting = $derived($staged.filter((s) => ids.includes(s.activity.id)));
  let current = $state<number | null>(null);
  let error = $state<string | null>(null);
  const currentStaged = $derived(waiting.find((s) => s.activity.id === current) ?? null);

  function mergeCurrentWithDuplicate() {
    if (currentStaged) openDuplicateMerge(currentStaged, "review");
  }

  $effect(() => {
    if (waiting.length === 0) closeFullScreen();
    else if (current === null || !waiting.some((s) => s.activity.id === current)) current = waiting[0].activity.id;
  });

  function step(by: number) {
    const i = waiting.findIndex((s) => s.activity.id === current);
    const next = waiting[i + by];
    if (next) current = next.activity.id;
  }

  /** Acts on the shown activity, then shows the next one. */
  async function decide(f: (ids: number[]) => Promise<void>) {
    if (current === null) return;
    const i = waiting.findIndex((s) => s.activity.id === current);
    const after = waiting[i + 1] ?? waiting[i - 1] ?? null;
    try {
      await f([current]);
      current = after?.activity.id ?? null;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(() =>
    onActions({
      "activity-next": () => step(1),
      "activity-previous": () => step(-1),
    }),
  );
</script>

<div class="screen">
  <header class="row">
    <strong>Review new activities</strong>
    <span class="muted">{waiting.length} waiting</span>
    {#if error}<span class="error">{error}</span>{/if}
    <span class="grow"></span>
    <button onclick={() => step(-1)} title="Previous">‹</button>
    <button onclick={() => step(1)} title="Next">›</button>
    <button onclick={closeFullScreen}>Back to the list</button>
  </header>
  <div class="body">
    <SplitView name="review" width={300}>
      {#snippet side()}
        <ul>
          {#each waiting as s (s.activity.id)}
            {@const a = s.activity}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <li class:selected={a.id === current} onclick={() => (current = a.id)}>
              <span class="bar" style:background={activitySportColour(a)}></span>
              <div class="grow">
                <div class="row">
                  <strong class="grow name">{a.name}</strong>
                  <input
                    class="label"
                    value={$mergeLabels[a.id] ?? ""}
                    placeholder="–"
                    title="Merge label, e.g. A1"
                    onclick={(e) => e.stopPropagation()}
                    onchange={(e) => mergeLabels.update((l) => ({ ...l, [a.id]: tidyLabel((e.target as HTMLInputElement).value) }))}
                  />
                </div>
                <div class="muted row">
                  <span class="grow">{activityTime(a.start_utc, a.tz_offset_s)}</span>
                  <span>{duration(a.duration_s)}</span>
                </div>
                {#if s.likely_duplicate}<div class="muted">Looks like “{s.likely_duplicate.name}”</div>{/if}
              </div>
            </li>
          {/each}
        </ul>
      {/snippet}
      {#if current !== null}
        <ActivityPane id={current} deletable={false}>
          {#snippet actions()}
            {#if currentStaged?.likely_duplicate}
              <button
                type="button"
                class="merge-cta"
                onclick={mergeCurrentWithDuplicate}
                title={`Compare existing and imported fields with “${currentStaged.likely_duplicate.name}” and merge`}
              >{MERGE_CTA_LABEL}</button>
            {/if}
            <button class={currentStaged?.likely_duplicate ? "" : "primary"} onclick={() => decide(acceptStaged)}>Accept</button>
            <button onclick={() => decide((ids) => skipStaged(ids, false))} title="Offered again next time Harrier sees the file">Skip once</button>
            <button class="danger" onclick={() => decide((ids) => skipStaged(ids, true))} title="Never offer this file again">Skip for good</button>
          {/snippet}
        </ActivityPane>
      {/if}
    </SplitView>
  </div>
</div>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  header {
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }
  .body {
    flex: 1;
    min-height: 0;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    height: 100%;
  }
  li {
    display: flex;
    gap: 8px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    cursor: pointer;
  }
  li.selected {
    background: var(--selection);
  }
  .bar {
    width: 4px;
    border-radius: 2px;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label {
    width: 3.5em;
    text-transform: uppercase;
  }
  .merge-cta {
    background: #ea580c;
    border-color: #c2410c;
    color: #fff;
    font-weight: 600;
    padding: 3px 10px;
    line-height: 1.25;
  }
  .merge-cta:hover {
    background: #c2410c;
    border-color: #9a3412;
    color: #fff;
  }
</style>
