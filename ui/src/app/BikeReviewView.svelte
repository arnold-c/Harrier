<script lang="ts">
  // Full-screen bike review: bike maintenance's changes to approve (while
  // Harrier asks first) and activities given different bikes here and in
  // bike maintenance, in a list beside the regular activity pages, to judge
  // each in context. Bike maintenance is told on the next sync.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../api/client";
  import type { BikeConflict, Keep } from "../api/client";
  import { BIKE_CATEGORY, heldIn } from "../lib/equipment";
  import { equipment, equipmentName, restoreEquipment } from "../lib/equipment.svelte";
  import { activityTime, duration } from "../lib/format";
  import { activitySportColour } from "../lib/sports.svelte";
  import SplitView from "../layout/SplitView.svelte";
  import ActivityPane from "../views/activities/ActivityPane.svelte";
  import { onActions } from "./actions";
  import { closeFullScreen } from "./review";

  let conflicts = $state<BikeConflict[]>([]);
  let current = $state<number | null>(null);
  let error = $state<string | null>(null);
  let loaded = $state(false);
  const shown = $derived(conflicts.find((c) => c.activity.id === current) ?? null);
  const proposals = $derived(conflicts.filter((c) => c.kind === "proposal").length);

  const SET_BY: Record<string, string> = {
    user: "chosen by hand",
    rule: "from a rule",
    guess: "from a guess",
    harrier: "from Harrier",
    link: "from bike maintenance",
  };

  async function load() {
    try {
      await restoreEquipment();
      conflicts = await api.bikeConflicts();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loaded = true;
    }
  }

  onMount(() => {
    void load();
    return onActions({
      "activity-next": () => step(1),
      "activity-previous": () => step(-1),
    });
  });

  $effect(() => {
    if (loaded && conflicts.length === 0) closeFullScreen();
    else if (conflicts.length > 0 && (current === null || !conflicts.some((c) => c.activity.id === current))) {
      current = conflicts[0].activity.id;
    }
  });

  function step(by: number) {
    const i = conflicts.findIndex((c) => c.activity.id === current);
    const next = conflicts[i + by];
    if (next) current = next.activity.id;
  }

  const harriers = (c: BikeConflict) => heldIn(equipment.all, c.activity.equipment_ids, BIKE_CATEGORY)?.name ?? "No bike";
  const theirs = (c: BikeConflict) =>
    c.bikemaintenance_bike_id !== null
      ? (equipmentName(c.bikemaintenance_bike_id) ?? "a removed bike")
      : c.bikemaintenance_has_bike
        ? "a bike not here yet"
        : "No bike";

  /** Accepts (keeping bike maintenance's bikes) or declines every proposal. */
  async function resolveAll(side: Keep) {
    try {
      await api.resolveBikeProposals(side);
      current = null;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Keeps one app's bike for the shown activity, then shows the next. */
  async function keep(side: Keep) {
    if (!shown) return;
    const i = conflicts.findIndex((c) => c.activity.id === current);
    const after = conflicts[i + 1] ?? conflicts[i - 1] ?? null;
    try {
      await api.resolveBikeConflict(shown.activity.id, side);
      current = after?.activity.id ?? null;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="screen">
  <header class="row">
    <strong>Bike review</strong>
    <span class="muted">
      {conflicts.length - proposals} {conflicts.length - proposals === 1 ? "conflict" : "conflicts"}, {proposals}
      {proposals === 1 ? "change" : "changes"} from bike maintenance to approve
    </span>
    {#if error}<span class="error">{error}</span>{/if}
    <span class="grow"></span>
    {#if proposals > 0}
      <button onclick={() => resolveAll("bikemaintenance")} title="Take bike maintenance's bike for every change waiting for approval">Accept all</button>
      <button onclick={() => resolveAll("harrier")} title="Keep Harrier's bikes for every change waiting for approval">Decline all</button>
    {/if}
    <button onclick={() => step(-1)} title="Previous">‹</button>
    <button onclick={() => step(1)} title="Next">›</button>
    <button onclick={closeFullScreen}>Done</button>
  </header>
  <div class="body">
    <SplitView name="bike-review" width={320}>
      {#snippet side()}
        <ul>
          {#each conflicts as c (c.activity.id)}
            {@const a = c.activity}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <li class:selected={a.id === current} onclick={() => (current = a.id)}>
              <span class="bar" style:background={activitySportColour(a)}></span>
              <div class="grow">
                <strong class="name">{a.name}</strong>
                <div class="muted row">
                  <span class="grow">{activityTime(a.start_utc, a.tz_offset_s)}</span>
                  <span>{duration(a.duration_s)}</span>
                </div>
                <div class="bikes">
                  {#if c.kind === "proposal"}<span class="chip">to approve</span>{/if}
                  <span title="Harrier">{harriers(c)}</span>
                  <span class="muted">{c.kind === "proposal" ? "→" : "vs"}</span>
                  <span title="Bike maintenance">{theirs(c)}</span>
                </div>
              </div>
            </li>
          {/each}
        </ul>
      {/snippet}
      {#if shown}
        {#key shown.activity.id}
          <ActivityPane id={shown.activity.id} deletable={false}>
            {#snippet actions()}
              {@const missing = shown.bikemaintenance_has_bike && shown.bikemaintenance_bike_id === null}
              <span class="muted" title={new Date(shown.bikemaintenance_set_at).toLocaleString()}>
                Bike maintenance: {theirs(shown)}, {SET_BY[shown.bikemaintenance_set_by] ?? "set there"}
              </span>
              {#if shown.kind === "proposal"}
                <button
                  class="primary"
                  onclick={() => keep("bikemaintenance")}
                  disabled={missing}
                  title={missing ? "Accept or merge bike maintenance's bike in Settings → Equipment first" : "Take bike maintenance's bike here"}
                >Accept: {theirs(shown)}</button>
                <button onclick={() => keep("harrier")} title="Keep Harrier's bike and leave bike maintenance's as it is">Decline</button>
              {:else}
                <button class="primary" onclick={() => keep("harrier")}>Keep Harrier's: {harriers(shown)}</button>
                <button
                  onclick={() => keep("bikemaintenance")}
                  disabled={missing}
                  title={missing ? "Accept or merge bike maintenance's bike in Settings → Equipment first" : "Use bike maintenance's bike here"}
                >Use bike maintenance's: {theirs(shown)}</button>
              {/if}
            {/snippet}
          </ActivityPane>
        {/key}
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
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bikes {
    display: flex;
    gap: 6px;
    font-size: 0.9em;
  }
</style>
