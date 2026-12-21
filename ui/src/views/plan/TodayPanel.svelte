<script lang="ts">
  // A banner under the tab bar on the Activities, Overview, Calendar and
  // Plan tabs, when the setting asks for it (Settings → Planner → Plan
  // tab; off by default): the workouts on the calendar still to do today,
  // or tomorrow's when today has none left (lib/next-workout.ts). It stays
  // mounted across tabs, and a refresh keeps what is shown until the
  // answer differs, so the tabs below don't jump. Clicking a workout
  // opens it in the planned-workout editor, on whichever tab is shown.
  import { api, inTauri } from "../../api/client";
  import type { PlannedView } from "../../api/bindings";
  import { SPORT_COLOURS } from "../../lib/format";
  import { nextWorkout, sameNext, todayAndTomorrow, type NextWorkout } from "../../lib/next-workout";
  import { plannedChipText } from "../../lib/workouts";
  import { dataVersion, tab, type Tab } from "../../state/context";
  import { nextWorkoutBanner } from "../../state/planner";
  import PlannedEditor from "../workouts/PlannedEditor.svelte";

  /** The tabs it shows on. */
  const TABS: Tab[] = ["activities", "overview", "calendar", "plan"];

  let next = $state<NextWorkout | null>(null);
  let open = $state<PlannedView | null>(null);

  $effect(() => {
    void $dataVersion;
    if (!inTauri() || !$nextWorkoutBanner) {
      next = null;
      return;
    }
    const [today, tomorrow] = todayAndTomorrow();
    api
      .plannedList(today, tomorrow)
      .then((views) => {
        const found = nextWorkout(views, today, tomorrow);
        if (!sameNext(found, next)) next = found;
      })
      // Keep what is shown: a failed refresh is no reason to jump.
      .catch(() => {});
  });
</script>

{#if $nextWorkoutBanner && next && TABS.includes($tab)}
  <section class="next-workout">
    <strong class="day">{next.day === "today" ? "Today" : "Tomorrow"}</strong>
    <ul>
      {#each next.workouts as v (v.planned.id)}
        <li>
          <button class="workout" title="Open this workout" onclick={() => (open = v)}>
            <span class="badge sport" style:background={SPORT_COLOURS[v.workout.sport] ?? "#7f8c8d"}>{v.workout.sport}</span>
            {#if v.planned.time}<span class="muted">{v.planned.time.slice(0, 5)}</span>{/if}
            <span>{plannedChipText(v)}</span>
          </button>
        </li>
      {/each}
    </ul>
    {#if $tab !== "calendar"}<button onclick={() => tab.set("calendar")}>Calendar</button>{/if}
  </section>
{/if}

{#if open}
  {#key open.planned.id}
    <PlannedEditor view={open} onclose={() => (open = null)} />
  {/key}
{/if}

<style>
  .next-workout {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-subtle, rgba(128, 128, 128, 0.06));
    font-size: 0.88rem;
  }
  .day {
    flex-shrink: 0;
  }
  ul {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 16px;
    flex: 1;
    min-width: 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .workout {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 4px;
    border: none;
    border-radius: 4px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .workout:hover {
    background: var(--border);
  }
  .badge.sport {
    color: #fff;
    font-size: 0.72rem;
    font-weight: 600;
    text-transform: uppercase;
    padding: 2px 7px;
    border-radius: 4px;
  }
  .muted {
    color: var(--muted);
  }
</style>
