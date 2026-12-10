<script lang="ts">
  // The activity list, newest first. Search matches names, notes, workout
  // codes and the places routes pass; filters narrow by year, sport/sub-sport,
  // RPE, workout zone, workout code and test efforts; jump-to-date and external
  // activity selection automatically shift filters/window and scroll into view.
  import { onMount, tick } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Activity, Sport } from "../../api/client";
  import { onActions } from "../../app/actions";
  import { autocomplete } from "../../lib/autocomplete";
  import {
    SPORT_COLOURS,
    SPORT_LABELS,
    SUB_SPORTS,
    WORKOUT_ZONES,
    activityDate,
    activityTime,
    distance,
    duration,
    placeName,
    subSportLabel,
  } from "../../lib/format";
  import { activityListLimit, dataVersion, selectedActivity, units } from "../../state/context";

  let text = $state("");
  // "" for all, "bike" for a sport, "bike/road" for one of its sub-sports.
  let kind = $state("");
  const sport = $derived(kind.split("/")[0] as Sport | "");
  const subSport = $derived(kind.split("/")[1] ?? null);
  // "" for any year, else "YYYY".
  let year = $state("");
  let availableYears = $state<string[]>([]);
  let jumpDate = $state("");
  // "" for any, else a whole RPE or a zone number.
  let rpe = $state("");
  let zone = $state("");
  let code = $state("");
  let testsOnly = $state(false);
  const filtered = $derived(!!(text.trim() || kind || year || rpe || zone || code.trim() || testsOnly));
  let activities = $state<Activity[]>([]);
  let error = $state<string | null>(null);
  let extraLimit = $state(0);
  const effectiveLimit = $derived<number | null>(
    $activityListLimit === null ? null : $activityListLimit + extraLimit,
  );
  let listEl: HTMLUListElement | undefined = $state();
  let lastScrolledId: number | null = null;
  let locatingId: number | null = null;
  let loadSeq = 0;

  async function refreshYears() {
    if (!inTauri()) return;
    try {
      const [res] = await api.resolveRequests([
        {
          schema: 1,
          id: "activity-years",
          request: {
            kind: "metric-series",
            metric: "duration",
            aggregation: "month",
            stat: "sum",
            sports: [],
            from: null,
            to: null,
          },
        },
      ]);
      if (res?.result.kind === "metric-series") {
        const yrs = [...new Set(res.result.points.map((p) => p.date.slice(0, 4)))].sort((a, b) =>
          b.localeCompare(a),
        );
        if (yrs.length > 0) availableYears = yrs;
      }
    } catch {
      // Fall back to years seen in loaded activities.
    }
  }

  async function scrollToSelected(id: number) {
    await tick();
    const row = listEl?.querySelector<HTMLElement>(`li[data-activity-id="${id}"]`);
    if (row) {
      row.scrollIntoView({ block: "center", behavior: "smooth" });
      lastScrolledId = id;
    }
  }

  async function ensureSelectedVisible(targetId: number) {
    if (activities.some((a) => a.id === targetId)) {
      if (lastScrolledId !== targetId) await scrollToSelected(targetId);
      return;
    }
    if (locatingId === targetId) return;
    locatingId = targetId;
    try {
      const detail = await api.getActivity(targetId);
      const d = activityDate(detail.activity.start_utc, detail.activity.tz_offset_s);
      const targetYear = d.slice(0, 4);
      // Clear any narrowing filters that could hide the jumped-to activity, and
      // shift the year filter to that activity's year (unless showing all activities).
      let changed = false;
      if (text || kind || rpe || zone || code || testsOnly) {
        [text, kind, rpe, zone, code, testsOnly] = ["", "", "", "", "", false];
        changed = true;
      }
      if (effectiveLimit !== null && year !== targetYear) {
        year = targetYear;
        extraLimit = 0;
        changed = true;
      } else if (year && year !== targetYear) {
        year = targetYear;
        extraLimit = 0;
        changed = true;
      } else if (effectiveLimit !== null) {
        // Still outside current page size within the same year: load the full year.
        extraLimit = Math.max(extraLimit, 2000);
        changed = true;
      }
      if (!changed) {
        await load();
      }
    } catch {
      // Activity may not exist anymore.
    } finally {
      if (locatingId === targetId) locatingId = null;
    }
  }

  async function load() {
    const seq = ++loadSeq;
    try {
      const rows = await api.listActivities({
        text: text.trim() || null,
        sports: sport ? [sport] : [],
        sub_sports: subSport ? [subSport] : [],
        rpes: rpe ? [Number(rpe)] : [],
        workout_zones: zone ? [Number(zone)] : [],
        workout_code: code.trim() || null,
        from: year ? `${year}-01-01` : null,
        to: year ? `${year}-12-31` : null,
        limit: effectiveLimit,
        offset: null,
        tests_only: testsOnly,
      });
      if (seq !== loadSeq) return;
      activities = rows;
      error = null;
      if (availableYears.length === 0 && rows.length > 0) {
        availableYears = [...new Set(rows.map((a) => activityDate(a.start_utc, a.tz_offset_s).slice(0, 4)))].sort(
          (a, b) => b.localeCompare(a),
        );
      }
      const sel = $selectedActivity;
      if (sel === null && rows.length > 0) {
        selectedActivity.set(rows[0].id);
      } else if (sel !== null && rows.some((a) => a.id === sel) && lastScrolledId !== sel) {
        await scrollToSelected(sel);
      } else if (sel !== null && !rows.some((a) => a.id === sel)) {
        void ensureSelectedVisible(sel);
      }
    } catch (e) {
      if (seq === loadSeq) error = errorMessage(e);
    }
  }

  async function jumpToSelectedDate() {
    if (!jumpDate) return;
    try {
      const before = await api.listActivities({
        text: text.trim() || null,
        sports: sport ? [sport] : [],
        sub_sports: subSport ? [subSport] : [],
        rpes: rpe ? [Number(rpe)] : [],
        workout_zones: zone ? [Number(zone)] : [],
        workout_code: code.trim() || null,
        from: null,
        to: jumpDate,
        limit: 1,
        offset: null,
        tests_only: testsOnly,
      });
      let target = before[0];
      if (!target) {
        const after = await api.listActivities({
          text: text.trim() || null,
          sports: sport ? [sport] : [],
          sub_sports: subSport ? [subSport] : [],
          rpes: rpe ? [Number(rpe)] : [],
          workout_zones: zone ? [Number(zone)] : [],
          workout_code: code.trim() || null,
          from: jumpDate,
          to: null,
          limit: null,
          offset: null,
          tests_only: testsOnly,
        });
        target = after[after.length - 1];
      }
      if (target) {
        const targetYear = activityDate(target.start_utc, target.tz_offset_s).slice(0, 4);
        if (year && year !== targetYear) {
          year = targetYear;
          extraLimit = 0;
        }
        lastScrolledId = null;
        selectedActivity.set(target.id);
        await ensureSelectedVisible(target.id);
      }
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    void refreshYears();
  });

  $effect(() => {
    // Reload when filters, year, page size or data change.
    void [text, kind, year, rpe, zone, code, testsOnly, effectiveLimit, $dataVersion];
    void load();
  });

  $effect(() => {
    const sel = $selectedActivity;
    if (sel === null) return;
    if (activities.some((a) => a.id === sel)) {
      if (lastScrolledId !== sel) void scrollToSelected(sel);
    } else if (activities.length > 0 || filtered) {
      void ensureSelectedVisible(sel);
    }
  });

  function clearFilters() {
    [text, kind, year, rpe, zone, code, testsOnly] = ["", "", "", "", "", "", false];
    extraLimit = 0;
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

  onMount(() => {
    if (inTauri()) {
      void api.settingsGet("activity_list_limit").then((v) => {
        if (v === "all") activityListLimit.set(null);
        else if (typeof v === "number" && v > 0) activityListLimit.set(Math.round(v));
      });
    }
    return onActions({
      "activity-next": () => step(1),
      "activity-previous": () => step(-1),
      "activity-find": () => {
        searchEl?.focus();
        searchEl?.select();
      },
      "activity-filters-clear": clearFilters,
    });
  });
</script>

<div class="list">
  <div class="filters">
    <input
      class="wide"
      type="search"
      placeholder="Search names, notes, places, workouts"
      bind:value={text}
      bind:this={searchEl}
    />
    <div class="row choices">
      <select
        bind:value={year}
        onchange={() => (extraLimit = 0)}
        title="Filter by year"
        aria-label="Filter by year"
      >
        <option value="">All years</option>
        {#each availableYears as y (y)}
          <option value={y}>{y}</option>
        {/each}
      </select>
      <input
        type="date"
        class="jump-date"
        bind:value={jumpDate}
        onchange={jumpToSelectedDate}
        title="Jump to nearest activity on or before this date"
        aria-label="Jump to date"
      />
    </div>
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
  <ul tabindex="0" onkeydown={keydown} bind:this={listEl}>
    {#each activities as a (a.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        data-activity-id={a.id}
        class:selected={a.id === $selectedActivity}
        onclick={() => {
          lastScrolledId = a.id;
          selectedActivity.set(a.id);
        }}
      >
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
  {#if effectiveLimit !== null && activities.length >= effectiveLimit}
    <div class="row more-row">
      <button class="grow" onclick={() => (extraLimit += $activityListLimit ?? 200)}>Show more</button>
      <button onclick={() => activityListLimit.set(null)} title="Show every activity in the list">Show all</button>
    </div>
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
  .choices select,
  .jump-date {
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
  .more-row {
    gap: 6px;
    padding: 6px 8px;
    border-top: 1px solid var(--border);
  }
</style>
