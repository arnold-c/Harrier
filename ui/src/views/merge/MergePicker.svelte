<script lang="ts">
  // Chooses activities to merge with the one shown: those around its date,
  // and whether to stack their streams or extend it with them, one after
  // another.
  import { api, errorMessage } from "../../api/client";
  import type { Activity, MergeMode } from "../../api/client";
  import { showFullScreen } from "../../app/review";
  import { escapeClose } from "../../lib/escape";
  import { activityDate, activityTime, addDays, distance, duration } from "../../lib/format";
  import { activitySportColour } from "../../lib/sports.svelte";
  import { MODE_LABELS, byStart, guessMode } from "../../lib/merge";
  import { sportUnits } from "../../state/context";

  let { activity, onclose }: { activity: Activity; onclose: () => void } = $props();

  const day = $derived(activityDate(activity.start_utc, activity.tz_offset_s));
  let days = $state(1);
  let nearby = $state<Activity[]>([]);
  let ticked = $state<Record<number, boolean>>({});
  let mode = $state<MergeMode | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    const [from, to] = [addDays(day, -days), addDays(day, days)];
    api
      .listActivities({ from, to, limit: 200 })
      .then((list) => {
        nearby = byStart(list.filter((a) => a.id !== activity.id));
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const chosen = $derived(nearby.filter((a) => ticked[a.id]));
  const guessed = $derived(guessMode([activity, ...chosen]));
  const shownMode = $derived(mode ?? guessed);
  const MODES: MergeMode[] = ["combine", "join"];

  function next() {
    // Combine keeps this activity first, as the base; Join goes by time.
    const ids = shownMode === "combine" ? [activity, ...byStart(chosen)] : byStart([activity, ...chosen]);
    showFullScreen({ kind: "merge", queue: [{ ids: ids.map((a) => a.id), mode: shownMode, label: null }], from: "library" });
    onclose();
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal" role="dialog" aria-modal="true" aria-label="Merge activities">
    <h3>Merge “{activity.name}” with…</h3>
    {#if error}<p class="error">{error}</p>{/if}
    <label class="muted">
      Activities within
      <select bind:value={days}>
        <option value={1}>a day</option>
        <option value={7}>a week</option>
        <option value={31}>a month</option>
      </select>
      of {activityTime(activity.start_utc, activity.tz_offset_s)}
    </label>
    <ul>
      {#each nearby as a (a.id)}
        <li>
          <label class="row">
            <input type="checkbox" bind:checked={ticked[a.id]} />
            <span class="bar" style:background={activitySportColour(a)}></span>
            <span class="grow">{a.name}</span>
            <span class="muted">{activityTime(a.start_utc, a.tz_offset_s)} · {duration(a.duration_s)}{a.distance_m ? ` · ${distance(a.distance_m, $sportUnits(a.sport, a.sub_sport))}` : ""}</span>
          </label>
        </li>
      {:else}
        <li class="muted">No other activities then.</li>
      {/each}
    </ul>
    <div class="row">
      {#each MODES as m (m)}
        <label><input type="radio" name="merge-mode" checked={shownMode === m} onchange={() => (mode = m)} /> {MODE_LABELS[m]}</label>
      {/each}
    </div>
    <p class="muted">
      {shownMode === "combine"
        ? "Recordings of the same session side by side, such as a watch and a bike computer: one activity with every stream, this one as the base."
        : "Recordings of one session in parts, such as a ride saved in two halves: one longer activity, in time order (you can reorder them next)."}
    </p>
    <div class="row">
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" disabled={chosen.length === 0} onclick={next}>Set up merge…</button>
    </div>
  </div>
</div>

<style>
  h3 {
    margin: 0 0 8px;
  }
  ul {
    list-style: none;
    margin: 8px 0;
    padding: 0;
    max-height: 40vh;
    overflow: auto;
  }
  li {
    padding: 3px 0;
  }
  .bar {
    width: 4px;
    height: 1.2em;
    border-radius: 2px;
  }
</style>
