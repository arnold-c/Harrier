<script lang="ts">
  // Overview tab: the season pane on the left and date-range pages on the
  // right. Choosing a season or rolling range filters every tile.
  import { makeContext } from "../../layout/context";
  import PageView from "../../layout/PageView.svelte";
  import { dataVersion, rangeChoice, units } from "../../state/context";
  import CpFitDialog from "./CpFitDialog.svelte";
  import SeasonPane from "./SeasonPane.svelte";

  let fitting = $state(false);

  const ctx = $derived(
    makeContext({
      activity: null,
      range: $rangeChoice.range,
      season: $rangeChoice.type === "season" ? $rangeChoice.id : null,
    }),
  );
</script>

<div class="split">
  <aside class="panel"><SeasonPane onfitcp={() => (fitting = true)} /></aside>
  <section class="main">
    <div class="row title">
      <h2 class="grow">{$rangeChoice.name}</h2>
      <span class="muted">{$rangeChoice.range.from} – {$rangeChoice.range.to}</span>
    </div>
    {#key JSON.stringify($rangeChoice) + $units}
      <PageView tab="overview" {ctx} version={$dataVersion} />
    {/key}
  </section>
</div>

{#if fitting}
  <CpFitDialog onclose={() => (fitting = false)} />
{/if}

<style>
  .split {
    display: grid;
    grid-template-columns: 260px 1fr;
    gap: 8px;
    height: 100%;
    min-height: 0;
    padding: 8px;
  }
  aside {
    min-height: 0;
    overflow: hidden;
  }
  .main {
    min-width: 0;
    overflow: auto;
  }
  .title {
    padding: 4px;
  }
  h2 {
    margin: 0;
    font-size: 17px;
  }
</style>
