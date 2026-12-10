<script lang="ts">
  // Overview tab: the season pane on the left and date-range pages on the
  // right. Choosing a season or rolling range filters every tile.
  import { onMount } from "svelte";
  import { onActions } from "../../app/actions";
  import { makeContext } from "../../layout/context";
  import PageView from "../../layout/PageView.svelte";
  import SplitView from "../../layout/SplitView.svelte";
  import type { SavedCpFit } from "../../api/bindings";
  import { dataVersion, rangeChoice, units } from "../../state/context";
  import CpFitDialog from "./CpFitDialog.svelte";
  import CpTimelineGanttModal from "./CpTimelineGanttModal.svelte";
  import SeasonPane from "./SeasonPane.svelte";

  let fitting = $state(false);
  let inspectingFit = $state<SavedCpFit | null>(null);
  let cpTimeline = $state(false);

  onMount(() =>
    onActions({
      "fit-cp": () => {
        inspectingFit = null;
        fitting = true;
      },
    }),
  );

  const ctx = $derived.by(() => {
    void $units;
    return makeContext({
      activity: null,
      range: $rangeChoice.range,
      season: $rangeChoice.type === "season" ? $rangeChoice.id : null,
    });
  });
</script>

<SplitView name="overview" width={260}>
  {#snippet side()}<SeasonPane onfitcp={() => { inspectingFit = null; fitting = true; }} oncptimeline={() => (cpTimeline = true)} />{/snippet}
  <section class="main">
    <div class="row title">
      <h2 class="grow">{$rangeChoice.name}</h2>
      <span class="muted">{$rangeChoice.range.from} – {$rangeChoice.range.to}</span>
    </div>
    <PageView tab="overview" {ctx} version={$dataVersion} />
  </section>
</SplitView>

{#if fitting}
  <CpFitDialog
    initialFit={inspectingFit}
    onclose={() => {
      fitting = false;
      inspectingFit = null;
    }}
  />
{/if}

{#if cpTimeline}
  <CpTimelineGanttModal
    onclose={() => (cpTimeline = false)}
    onopenfit={(f) => {
      cpTimeline = false;
      inspectingFit = f;
      fitting = true;
    }}
  />
{/if}

<style>
  .main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    /* The page view scrolls its own grid below the title. */
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .title {
    padding: 4px;
  }
  h2 {
    margin: 0;
    font-size: calc(17px * var(--font-scale, 1));
  }
</style>
