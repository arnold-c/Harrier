<script lang="ts">
  // The activity list: search, sport and sub-sport filter, newest first.
  import { api, errorMessage } from "../../api/client";
  import type { Activity, Sport } from "../../api/client";
  import {
    SPORT_COLOURS,
    SPORT_LABELS,
    SUB_SPORTS,
    activityTime,
    distance,
    duration,
    subSportLabel,
  } from "../../lib/format";
  import { dataVersion, selectedActivity, units } from "../../state/context";

  let text = $state("");
  // "" for all, "bike" for a sport, "bike/road" for one of its sub-sports.
  let kind = $state("");
  const sport = $derived(kind.split("/")[0] as Sport | "");
  const subSport = $derived(kind.split("/")[1] ?? null);
  let testsOnly = $state(false);
  let activities = $state<Activity[]>([]);
  let error = $state<string | null>(null);
  let limit = $state(200);

  async function load() {
    try {
      activities = await api.listActivities({
        text: text.trim() || null,
        sports: sport ? [sport] : [],
        sub_sports: subSport ? [subSport] : [],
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
    void [text, kind, testsOnly, limit, $dataVersion];
    load();
  });

  function keydown(e: KeyboardEvent) {
    const i = activities.findIndex((a) => a.id === $selectedActivity);
    if (e.key === "ArrowDown" && i < activities.length - 1) selectedActivity.set(activities[i + 1].id);
    else if (e.key === "ArrowUp" && i > 0) selectedActivity.set(activities[i - 1].id);
    else return;
    e.preventDefault();
  }
</script>

<div class="list">
  <div class="filters">
    <input class="grow" placeholder="Search" bind:value={text} />
    <select bind:value={kind}>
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
    <label class="muted" title="Only activities marked as tests"><input type="checkbox" bind:checked={testsOnly} /> Tests</label>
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
        </div>
      </li>
    {:else}
      <li class="muted empty">No activities yet. Drop FIT, GPX or TCX files on the window, or use File → Import.</li>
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
    gap: 6px;
    padding: 8px;
    align-items: center;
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
