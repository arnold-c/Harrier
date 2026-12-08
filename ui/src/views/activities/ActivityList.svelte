<script lang="ts">
  // The activity list, newest first. Search matches names, notes, workout
  // codes and the places routes pass; filters narrow by sport or sub-sport,
  // RPE, workout zone, workout code and test efforts.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { Activity, Sport } from "../../api/client";
  import { onActions } from "../../app/actions";
  import { autocomplete } from "../../lib/autocomplete";
  import {
    SPORT_COLOURS,
    SPORT_LABELS,
    SUB_SPORTS,
    WORKOUT_ZONES,
    activityTime,
    distance,
    duration,
    placeName,
    subSportLabel,
  } from "../../lib/format";
  import { dataVersion, selectedActivity, units } from "../../state/context";

  let text = $state("");
  // "" for all, "bike" for a sport, "bike/road" for one of its sub-sports.
  let kind = $state("");
  const sport = $derived(kind.split("/")[0] as Sport | "");
  const subSport = $derived(kind.split("/")[1] ?? null);
  // "" for any, else a whole RPE or a zone number.
  let rpe = $state("");
  let zone = $state("");
  let code = $state("");
  let testsOnly = $state(false);
  const filtered = $derived(!!(text.trim() || kind || rpe || zone || code.trim() || testsOnly));
  let activities = $state<Activity[]>([]);
  let error = $state<string | null>(null);
  let limit = $state(200);

  async function load() {
    try {
      activities = await api.listActivities({
        text: text.trim() || null,
        sports: sport ? [sport] : [],
        sub_sports: subSport ? [subSport] : [],
        rpes: rpe ? [Number(rpe)] : [],
        workout_zones: zone ? [Number(zone)] : [],
        workout_code: code.trim() || null,
        from: null,
        to: null,
        limit,
        offset: null,
        tests_only: testsOnly,
      });
      error = null;
      if ($selectedActivity === null && activities.length > 0) selectedActivity.set(activities[0].id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    // Reload when filters or data change.
    void [text, kind, rpe, zone, code, testsOnly, limit, $dataVersion];
    load();
  });

  function clearFilters() {
    [text, kind, rpe, zone, code, testsOnly] = ["", "", "", "", "", false];
  }

  /** Selects the activity `by` places down the list; false at either end. */
  function step(by: number): boolean {
    const next = activities[activities.findIndex((a) => a.id === $selectedActivity) + by];
    if (next) selectedActivity.set(next.id);
    return !!next;
  }

  function keydown(e: KeyboardEvent) {
    if ((e.key === "ArrowDown" && step(1)) || (e.key === "ArrowUp" && step(-1))) e.preventDefault();
  }

  let searchEl: HTMLInputElement | undefined = $state();

  onMount(() =>
    onActions({
      "activity-next": () => step(1),
      "activity-previous": () => step(-1),
      "activity-find": () => {
        searchEl?.focus();
        searchEl?.select();
      },
      "activity-filters-clear": clearFilters,
    }),
  );
</script>

<div class="list">
  <div class="filters">
    <input class="wide" type="search" placeholder="Search names, notes, places, workouts" bind:value={text} bind:this={searchEl} />
    <div class="row choices">
      <select bind:value={kind} title="Sport">
        <option value="">All sports</option>
        {#each Object.entries(SPORT_LABELS) as [key, label] (key)}
          {@const subs = SUB_SPORTS[key as Sport]}
          {#if subs.length}
            <optgroup {label}>
              <option value={key}>All {label.toLowerCase()}</option>
              {#each subs as sub (sub)}
                <option value={`${key}/${sub}`}>{subSportLabel(sub)}</option>
              {/each}
            </optgroup>
          {:else}
            <option value={key}>{label}</option>
          {/if}
        {/each}
      </select>
      <select bind:value={rpe} title="RPE">
        <option value="">Any RPE</option>
        {#each Array.from({ length: 10 }, (_, i) => i + 1) as r (r)}<option value={String(r)}>RPE {r}</option>{/each}
      </select>
      <select bind:value={zone} title="Workout zone">
        <option value="">Any zone</option>
        {#each WORKOUT_ZONES as z (z.zone)}<option value={String(z.zone)}>{z.label}</option>{/each}
      </select>
      <label class="muted" title="Only activities marked as tests"><input type="checkbox" bind:checked={testsOnly} /> Tests</label>
    </div>
    <div class="row">
      <input
        class="grow"
        type="search"
        placeholder="Workout code, e.g. 5x10min"
        title="Every word must appear in the workout code"
        bind:value={code}
        use:autocomplete={{ source: () => api.workoutCodes(), onpick: (v) => (code = v) }}
      />
      {#if filtered}<button onclick={clearFilters} title="Clear the search and filters">Clear</button>{/if}
    </div>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <ul tabindex="0" onkeydown={keydown}>
    {#each activities as a (a.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li class:selected={a.id === $selectedActivity} onclick={() => selectedActivity.set(a.id)}>
        <span class="bar" style:background={SPORT_COLOURS[a.sport]}></span>
        <div class="grow">
          <div class="row">
            <strong class="grow name">{a.name}</strong>
            {#if a.sub_sport}<span class="muted sub">{subSportLabel(a.sub_sport)}</span>{/if}
            {#if a.is_test}<span class="chip" style:background="var(--accent)">test</span>{/if}
          </div>
          <div class="muted row">
            <span class="grow">{activityTime(a.start_utc, a.tz_offset_s)}</span>
            <span>{duration(a.duration_s)}</span>
            {#if a.distance_m}<span>{distance(a.distance_m, $units)}</span>{/if}
          </div>
          {#if a.workout_zone || a.workout_code || a.places.length}
            <div class="muted row">
              {#if a.workout_zone}<span class="zone">Z{a.workout_zone}</span>{/if}
              <span class="grow clip" title={a.workout_code ?? ""}>{a.workout_code ?? ""}</span>
              {#if a.places.length}<span class="clip place" title={a.places.join(" → ")}>{placeName(a.places[0])}</span>{/if}
            </div>
          {/if}
        </div>
      </li>
    {:else}
      {#if filtered}
        <li class="muted empty">No activities match.</li>
      {:else}
        <li class="muted empty">No activities yet. Drop FIT, GPX or TCX files on the window, or use File → Import.</li>
      {/if}
    {/each}
  </ul>
  {#if activities.length === limit}
    <button onclick={() => (limit += 200)}>Show more</button>
  {/if}
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .filters {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
  }
  .wide {
    width: 100%;
  }
  .choices {
    flex-wrap: wrap;
    gap: 6px;
  }
  .choices select {
    flex: 1 1 auto;
    min-width: 0;
  }
  .clip {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .place {
    max-width: 45%;
  }
  .zone {
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    flex: 1;
    outline: none;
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
  .sub {
    white-space: nowrap;
  }
  .empty {
    cursor: default;
    white-space: normal;
  }
</style>
