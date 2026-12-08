<script lang="ts">
  // Activities tab: the list on the left, the selected activity on the right.
  import { api, errorMessage } from "../../api/client";
  import { SPORT_COLOURS, SPORT_LABELS, activityTime } from "../../lib/format";
  import { activityDetail, clearActivitySelection, dataVersion, selectedActivity } from "../../state/context";
  import ActivityList from "./ActivityList.svelte";

  let error = $state<string | null>(null);

  $effect(() => {
    const id = $selectedActivity;
    void $dataVersion;
    clearActivitySelection();
    if (id === null) {
      activityDetail.set(null);
      return;
    }
    api
      .getActivity(id)
      .then((d) => {
        activityDetail.set(d);
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });
</script>

<div class="split">
  <aside class="panel"><ActivityList /></aside>
  <section class="main">
    {#if error}<p class="error">{error}</p>{/if}
    {#if $activityDetail}
      {@const a = $activityDetail.activity}
      <header class="row">
        <span class="chip" style:background={SPORT_COLOURS[a.sport]}>{SPORT_LABELS[a.sport]}</span>
        <h2 class="grow">{a.name}</h2>
        <span class="muted">{activityTime(a.start_utc, a.tz_offset_s)}</span>
      </header>
    {:else}
      <p class="muted">Select an activity.</p>
    {/if}
  </section>
</div>

<style>
  .split {
    display: grid;
    grid-template-columns: 320px 1fr;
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
    min-height: 0;
    overflow: auto;
  }
  h2 {
    margin: 0;
    font-size: 17px;
  }
  header {
    padding: 4px 4px 8px;
  }
</style>
