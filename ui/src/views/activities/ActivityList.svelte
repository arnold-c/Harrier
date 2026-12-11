<script lang="ts">
  // The activity list, newest first. Search matches names, notes, workout
  // codes and the places routes pass; filters narrow by year/season/block/phase,
  // sport/sub-sport, RPE, workout zone, workout code and test efforts;
  // jump-to-date and external activity selection automatically shift the
  // window and scroll into view.
  import { onMount, tick, untrack } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Activity, Season, Sport } from "../../api/client";
  import { onActions, runAction } from "../../app/actions";
  import { openReview, pendingMergesByActivity } from "../../app/review";
  import { autocomplete } from "../../lib/autocomplete";
  import {
    SPORT_COLOURS,
    SPORT_LABELS,
    SUB_SPORTS,
    WORKOUT_ZONES,
    activityDate,
    activityTime,
    addDays,
    distance,
    duration,
    placeName,
    subSportLabel,
  } from "../../lib/format";
  import { resolvePeriodBounds } from "../../lib/period-picker";
  import type { PeriodValue } from "../../lib/period-picker";
  import { activityListLimit, dataVersion, selectedActivity, units } from "../../state/context";
  import PeriodPicker from "./PeriodPicker.svelte";

  let text = $state("");
  // "" for all, "bike" for a sport, "bike/road" for one of its sub-sports.
  let kind = $state("");
  const sport = $derived(kind.split("/")[0] as Sport | "");
  const subSport = $derived(kind.split("/")[1] ?? null);
  // Selected period: "All years", a calendar year, or an Overview season/block/phase.
  let period = $state<PeriodValue>({ kind: "all" });
  let availableYears = $state<string[]>([]);
  let seasons = $state<Season[]>([]);
  const periodBounds = $derived(resolvePeriodBounds(period, seasons));
  let jumpDate = $state("");
  // Active date anchor for jump-to-date while period is reset to "All years".
  let jumpAnchorDate = $state("");
  // "" for any, else a whole RPE or a zone number.
  let rpe = $state("");
  let zone = $state("");
  let code = $state("");
  let testsOnly = $state(false);
  let unconfirmedOnly = $state(false);
  let pendingMergesOnly = $state(false);
  let unconfirmedActivityIds = $state<Set<number>>(new Set());
  const pendingMergeCount = $derived($pendingMergesByActivity.size);
  const filtered = $derived(
    !!(
      text.trim() ||
      kind ||
      period.kind !== "all" ||
      jumpDate ||
      rpe ||
      zone ||
      code.trim() ||
      testsOnly ||
      unconfirmedOnly ||
      pendingMergesOnly
    ),
  );
  let activities = $state<Activity[]>([]);
  let error = $state<string | null>(null);
  let extraLimit = $state(0);
  const effectiveLimit = $derived<number | null>(
    $activityListLimit === null ? null : $activityListLimit + extraLimit,
  );
  let listEl: HTMLUListElement | undefined = $state();
  let lastScrolledId: number | null = null;
  let locatingId: number | null = null;
  let trackedSelectedId: number | null = null;
  // Only non-null while actively locating a newly selected or jumped-to activity,
  // so subsequent user filter/year edits are never overwritten by the active activity.
  let pendingLocateId: number | null = null;
  let pendingLocateKeepFilters = false;
  let loadedOnce = false;
  let loadSeq = 0;
  let jumpSeq = 0;

  function cancelLocate() {
    pendingLocateId = null;
    pendingLocateKeepFilters = false;
    locatingId = null;
    jumpSeq += 1;
  }

  function mergeYears(years: Iterable<string>) {
    const set = new Set(availableYears);
    let added = false;
    for (const y of years) {
      if (y && !set.has(y)) {
        set.add(y);
        added = true;
      }
    }
    if (added) {
      availableYears = [...set].sort((a, b) => b.localeCompare(a));
    }
  }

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

  async function refreshSeasons() {
    try {
      const list = await api.seasonsList();
      seasons = list;
      const activeSeasonId = period.kind === "season" ? period.id : null;
      if (activeSeasonId !== null && !list.some((s) => s.id === activeSeasonId)) {
        period = { kind: "all" };
      }
    } catch {
      // Leave seasons empty when unavailable.
    }
  }

  async function refreshUnconfirmed() {
    try {
      const ids = await api.segmentsUnconfirmedActivities();
      unconfirmedActivityIds = new Set(ids);
      if (ids.length === 0 && unconfirmedOnly) unconfirmedOnly = false;
    } catch {
      unconfirmedActivityIds = new Set();
    }
  }

  function selectPeriod(next: PeriodValue) {
    cancelLocate();
    period = next;
    jumpDate = "";
    jumpAnchorDate = "";
    extraLimit = 0;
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
    if (pendingLocateId !== targetId) return;
    if (activities.some((a) => a.id === targetId)) {
      pendingLocateId = null;
      pendingLocateKeepFilters = false;
      if (lastScrolledId !== targetId) await scrollToSelected(targetId);
      return;
    }
    if (locatingId === targetId) return;
    locatingId = targetId;
    try {
      const detail = await api.getActivity(targetId);
      if (pendingLocateId !== targetId) return;
      const d = activityDate(detail.activity.start_utc, detail.activity.tz_offset_s);
      const targetYear = d.slice(0, 4);
      mergeYears([targetYear]);
      // Clear any narrowing filters that could hide an externally selected activity,
      // and shift the year filter to that activity's year (unless showing all activities).
      let changed = false;
      if (!pendingLocateKeepFilters && (text || kind || rpe || zone || code || testsOnly || unconfirmedOnly || pendingMergesOnly)) {
        [text, kind, rpe, zone, code, testsOnly, unconfirmedOnly, pendingMergesOnly] = ["", "", "", "", "", false, false, false];
        changed = true;
      }
      const alreadyOnTargetYear = period.kind === "year" && period.year === targetYear;
      if (effectiveLimit !== null && (!alreadyOnTargetYear || jumpAnchorDate !== "")) {
        period = { kind: "year", year: targetYear };
        jumpDate = "";
        jumpAnchorDate = "";
        extraLimit = 0;
        changed = true;
      } else if (period.kind !== "all" && !alreadyOnTargetYear) {
        period = { kind: "year", year: targetYear };
        jumpDate = "";
        jumpAnchorDate = "";
        extraLimit = 0;
        changed = true;
      } else if (effectiveLimit !== null && extraLimit < 2000 && activities.length >= effectiveLimit) {
        // Still outside current page size within the same year: load the full year.
        extraLimit = 2000;
        changed = true;
      }
      if (!changed && pendingLocateId === targetId) {
        // Already showing the full matching window for this activity's year;
        // stop locating so we never loop or override later filter changes.
        pendingLocateId = null;
        pendingLocateKeepFilters = false;
      }
    } catch {
      // Activity may not exist anymore.
      if (pendingLocateId === targetId) {
        pendingLocateId = null;
        pendingLocateKeepFilters = false;
      }
    } finally {
      if (locatingId === targetId) locatingId = null;
    }
  }

  async function load() {
    const seq = ++loadSeq;
    try {
      const base = {
        text: text.trim() || null,
        sports: sport ? [sport] : [],
        sub_sports: subSport ? [subSport] : [],
        rpes: rpe ? [Number(rpe)] : [],
        workout_zones: zone ? [Number(zone)] : [],
        workout_code: code.trim() || null,
        offset: null,
        tests_only: testsOnly,
        unconfirmed_segments_only: unconfirmedOnly,
      };
      let rows: Activity[];
      if (pendingMergesOnly) {
        const pendingMap = $pendingMergesByActivity;
        const all = await api.listActivities({
          ...base,
          from: periodBounds.from,
          to: periodBounds.to,
          limit: null,
        });
        if (seq !== loadSeq) return;
        rows = all.filter((a) => pendingMap.has(a.id));
      } else if (period.kind === "all" && jumpAnchorDate && effectiveLimit !== null) {
        // Center the page window around the jumped-to date while period stays "All years".
        const afterCap = Math.floor(effectiveLimit / 2);
        const afterAll =
          afterCap > 0
            ? await api.listActivities({
                ...base,
                from: addDays(jumpAnchorDate, 1),
                to: null,
                limit: null,
              })
            : [];
        if (seq !== loadSeq) return;
        const newer = afterCap > 0 ? afterAll.slice(-afterCap) : [];
        const beforeLimit = Math.max(1, effectiveLimit - newer.length);
        const older = await api.listActivities({
          ...base,
          from: null,
          to: jumpAnchorDate,
          limit: beforeLimit,
        });
        if (seq !== loadSeq) return;
        const extraNewer = effectiveLimit - newer.length - older.length;
        const finalNewer = extraNewer > 0 ? afterAll.slice(-(newer.length + extraNewer)) : newer;
        rows = [...finalNewer, ...older];
      } else {
        rows = await api.listActivities({
          ...base,
          from: periodBounds.from,
          to: periodBounds.to,
          limit: effectiveLimit,
        });
        if (seq !== loadSeq) return;
      }
      loadedOnce = true;
      activities = rows;
      error = null;
      if (rows.length > 0) {
        mergeYears(rows.map((a) => activityDate(a.start_utc, a.tz_offset_s).slice(0, 4)));
      }
      const sel = $selectedActivity;
      if (sel === null && rows.length > 0) {
        trackedSelectedId = rows[0].id;
        pendingLocateId = null;
        pendingLocateKeepFilters = false;
        lastScrolledId = rows[0].id;
        selectedActivity.set(rows[0].id);
      } else if (sel !== null && rows.some((a) => a.id === sel)) {
        if (pendingLocateId === sel) {
          pendingLocateId = null;
          pendingLocateKeepFilters = false;
        }
        if (lastScrolledId !== sel) await scrollToSelected(sel);
      } else if (sel !== null && pendingLocateId === sel) {
        void ensureSelectedVisible(sel);
      }
    } catch (e) {
      if (seq === loadSeq) error = errorMessage(e);
    }
  }

  async function jumpToSelectedDate() {
    if (!jumpDate) {
      cancelLocate();
      jumpAnchorDate = "";
      extraLimit = 0;
      return;
    }
    const seq = ++jumpSeq;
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
        unconfirmed_segments_only: unconfirmedOnly,
      });
      if (seq !== jumpSeq) return;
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
          unconfirmed_segments_only: unconfirmedOnly,
        });
        if (seq !== jumpSeq) return;
        target = after[after.length - 1];
      }
      const prevWasAll = period.kind === "all";
      const prevAnchor = jumpAnchorDate;
      const prevExtraLimit = extraLimit;
      const nextAnchor = target ? activityDate(target.start_utc, target.tz_offset_s) : "";
      // Using jump-to-date resets the period selector back to its default ("All years").
      period = { kind: "all" };
      jumpAnchorDate = nextAnchor;
      extraLimit = 0;
      if (target) {
        trackedSelectedId = target.id;
        lastScrolledId = null;
        selectedActivity.set(target.id);
        const windowUnchanged = prevWasAll && prevAnchor === nextAnchor && prevExtraLimit === 0;
        if (windowUnchanged && activities.some((a) => a.id === target.id)) {
          pendingLocateId = null;
          pendingLocateKeepFilters = false;
          await scrollToSelected(target.id);
        } else {
          pendingLocateId = target.id;
          pendingLocateKeepFilters = true;
          if (windowUnchanged && loadedOnce) {
            await ensureSelectedVisible(target.id);
          }
        }
      }
    } catch (e) {
      if (seq === jumpSeq) error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    void refreshYears();
    void refreshSeasons();
    void refreshUnconfirmed();
  });

  $effect(() => {
    if ($pendingMergesByActivity.size === 0 && pendingMergesOnly) {
      pendingMergesOnly = false;
    }
  });

  $effect(() => {
    // Reload when filters, period, jump window, page size or data change.
    void [
      text,
      kind,
      periodBounds.from,
      periodBounds.to,
      period.kind,
      jumpAnchorDate,
      rpe,
      zone,
      code,
      testsOnly,
      unconfirmedOnly,
      pendingMergesOnly,
      $pendingMergesByActivity,
      effectiveLimit,
      $dataVersion,
    ];
    void load();
  });

  $effect(() => {
    const sel = $selectedActivity;
    if (sel === null) {
      trackedSelectedId = null;
      pendingLocateId = null;
      pendingLocateKeepFilters = false;
      return;
    }
    if (sel === trackedSelectedId) return;
    trackedSelectedId = sel;
    pendingLocateId = sel;
    pendingLocateKeepFilters = false;
    untrack(() => {
      if (!loadedOnce) return;
      if (activities.some((a) => a.id === sel)) {
        pendingLocateId = null;
        if (lastScrolledId !== sel) void scrollToSelected(sel);
      } else {
        void ensureSelectedVisible(sel);
      }
    });
  });

  function clearFilters() {
    cancelLocate();
    [text, kind, rpe, zone, code, testsOnly, unconfirmedOnly, pendingMergesOnly] = ["", "", "", "", "", false, false, false];
    period = { kind: "all" };
    jumpDate = "";
    jumpAnchorDate = "";
    extraLimit = 0;
  }

  /** Selects the activity `by` places down the list; false at either end. */
  function step(by: number): boolean {
    const next = activities[activities.findIndex((a) => a.id === $selectedActivity) + by];
    if (next) {
      trackedSelectedId = next.id;
      pendingLocateId = null;
      pendingLocateKeepFilters = false;
      selectedActivity.set(next.id);
      void scrollToSelected(next.id);
    }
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
      oninput={cancelLocate}
      bind:this={searchEl}
    />
    <div class="row choices">
      <PeriodPicker value={period} years={availableYears} {seasons} onselect={selectPeriod} />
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
      <select bind:value={kind} onchange={cancelLocate} title="Sport">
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
      <select bind:value={rpe} onchange={cancelLocate} title="RPE">
        <option value="">Any RPE</option>
        {#each Array.from({ length: 10 }, (_, i) => i + 1) as r (r)}<option value={String(r)}>RPE {r}</option>{/each}
      </select>
      <select bind:value={zone} onchange={cancelLocate} title="Workout zone">
        <option value="">Any zone</option>
        {#each WORKOUT_ZONES as z (z.zone)}<option value={String(z.zone)}>{z.label}</option>{/each}
      </select>
      <label class="muted" title="Only activities marked as tests"><input type="checkbox" bind:checked={testsOnly} onchange={cancelLocate} /> Tests</label>
    </div>
    <div class="row">
      <input
        class="grow"
        type="search"
        placeholder="Workout code, e.g. 5x10min"
        title="Every word must appear in the workout code"
        bind:value={code}
        oninput={cancelLocate}
        use:autocomplete={{
          source: () => api.workoutCodes(),
          onpick: (v) => {
            cancelLocate();
            code = v;
          },
        }}
      />
      {#if filtered}<button onclick={clearFilters} title="Clear the search and filters">Clear</button>{/if}
    </div>
    {#if pendingMergeCount > 0 || pendingMergesOnly}
      <div class="row pending-merge-bar">
        <button
          type="button"
          class="grow pending-merge-filter"
          class:active={pendingMergesOnly}
          onclick={() => {
            cancelLocate();
            pendingMergesOnly = !pendingMergesOnly;
          }}
          title="Filter activities to those with an import merge waiting for review"
        >
          {pendingMergesOnly ? `Showing merge reviews (${pendingMergeCount})` : `Pending merges (${pendingMergeCount})`}
        </button>
        <button type="button" onclick={openReview} title="Open the import review popup">Review…</button>
      </div>
    {/if}
    {#if unconfirmedActivityIds.size > 0 || unconfirmedOnly}
      <div class="row unconfirmed-bar">
        <button
          class="grow unconfirmed-filter"
          class:active={unconfirmedOnly}
          onclick={() => {
            cancelLocate();
            unconfirmedOnly = !unconfirmedOnly;
          }}
          title="Filter activities to those containing unconfirmed segments"
        >
          {unconfirmedOnly ? "Showing unconfirmed segments" : `Confirm segments (${unconfirmedActivityIds.size})`}
        </button>
        <button onclick={() => runAction("segments-review")} title="Open the segment review popup">Review…</button>
      </div>
    {/if}
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <ul tabindex="0" onkeydown={keydown} bind:this={listEl}>
    {#each activities as a (a.id)}
      {@const pendingMerge = $pendingMergesByActivity.get(a.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        data-activity-id={a.id}
        class:selected={a.id === $selectedActivity}
        class:has-unconfirmed={unconfirmedActivityIds.has(a.id)}
        class:has-pending-merge={!!pendingMerge}
        onclick={() => {
          trackedSelectedId = a.id;
          pendingLocateId = null;
          pendingLocateKeepFilters = false;
          lastScrolledId = a.id;
          selectedActivity.set(a.id);
        }}
      >
        <span class="bar" style:background={SPORT_COLOURS[a.sport]}></span>
        <div class="grow">
          <div class="row">
            <strong class="grow name">{a.name}</strong>
            {#if a.sub_sport}<span class="muted sub">{subSportLabel(a.sub_sport)}</span>{/if}
            {#if pendingMerge}<span class="chip pending-merge-chip" title={`Pending import merge waiting for review: “${pendingMerge.activity.name}”`}>merge</span>{/if}
            {#if unconfirmedActivityIds.has(a.id)}<span class="chip unconfirmed-chip" title="Contains an unconfirmed suggested segment">segment?</span>{/if}
            {#if a.is_test}<span class="chip" style:background="var(--accent)">test</span>{/if}
          </div>
          <div class="muted row">
            <span class="grow">{activityTime(a.start_utc, a.tz_offset_s)}</span>
            <span>{duration(a.duration_s)}</span>
            {#if a.distance_m}<span>{distance(a.distance_m, $units)}</span>{/if}
          </div>
          {#if a.workout_zone || a.workout_code || a.places.length || (a.keywords?.length ?? 0) > 0}
            <div class="muted row">
              {#if a.workout_zone}<span class="zone">Z{a.workout_zone}</span>{/if}
              <span class="grow clip" title={a.workout_code ?? ""}>{a.workout_code ?? ""}</span>
              {#if (a.keywords?.length ?? 0) > 0}<span class="clip kw" title={a.keywords?.join(", ")}>{a.keywords?.join(", ")}</span>{/if}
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
  .unconfirmed-bar,
  .pending-merge-bar {
    gap: 6px;
  }
  .pending-merge-filter {
    border-color: #ea580c;
    background: rgba(234, 88, 12, 0.14);
    color: #c2410c;
    font-weight: 600;
  }
  .pending-merge-filter.active {
    background: #ea580c;
    color: #fff;
  }
  li.has-pending-merge {
    box-shadow: inset 4px 0 0 #ea580c;
    background: rgba(234, 88, 12, 0.09);
  }
  li.has-pending-merge.selected {
    background: color-mix(in srgb, var(--selection) 72%, rgba(234, 88, 12, 0.28));
  }
  .pending-merge-chip {
    background: #ea580c;
    color: #fff;
    border: 1px solid #c2410c;
    font-weight: 600;
  }
  .unconfirmed-filter {
    border-color: #d97706;
    background: rgba(245, 158, 11, 0.14);
    color: #b45309;
    font-weight: 600;
  }
  .unconfirmed-filter.active {
    background: #d97706;
    color: #fff;
  }
  li.has-unconfirmed {
    box-shadow: inset 3px 0 0 #d97706;
  }
  .unconfirmed-chip {
    background: rgba(245, 158, 11, 0.2);
    color: #b45309;
    border: 1px solid #d97706;
  }
  .kw {
    max-width: 35%;
    font-style: italic;
  }
</style>
