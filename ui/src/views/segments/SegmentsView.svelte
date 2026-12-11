<script lang="ts">
  // Segments tab: filterable list of segments & full-activity routes on the left
  // (name, kind, (sub)sport, length, mean duration), route discovery dialog,
  // and the selected segment's header (with editable sub-sport) and pages on the right.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import { onActions, runAction } from "../../app/actions";
  import type { SegmentInfo, Sport } from "../../api/client";
  import { askConfirm, askText } from "../../lib/ask";
  import { NO_CHOICE } from "../../lib/efforts";
  import { SPORT_LABELS, SUB_SPORTS, distance, duration, elevation, subSportKey, subSportLabel } from "../../lib/format";
  import {
    EMPTY_SEGMENT_FILTER,
    effectiveSubSport,
    filterSegments,
    type SegmentKindFilter,
  } from "../../lib/segments";
  import { makeContext } from "../../layout/context";
  import PageView from "../../layout/PageView.svelte";
  import SplitView from "../../layout/SplitView.svelte";
  import { bumpData, dataVersion, effortChoice, selectedSegment, units } from "../../state/context";
  import RouteDiscoveryDialog from "./RouteDiscoveryDialog.svelte";

  const OTHER_SUB_SPORT = "*other";

  let segments = $state<SegmentInfo[]>([]);
  let error = $state<string | null>(null);
  let confirming = $state(false);
  let pendingSport = $state<Sport | null>(null);
  let discoverOpen = $state(false);
  let filtersOpen = $state(false);

  // Filter state
  let searchName = $state("");
  let kindFilter = $state<SegmentKindFilter>("all");
  let sportSub = $state("");
  let minLenText = $state("");
  let maxLenText = $state("");
  let minDurText = $state("");
  let maxDurText = $state("");
  let unconfirmedOnly = $state(false);

  const lengthUnitFactor = $derived($units === "imperial" ? 1609.344 : 1000);
  const lengthUnitLabel = $derived($units === "imperial" ? "mi" : "km");

  function parsePositive(text: string, factor: number): number | null {
    const t = text.trim();
    if (!t) return null;
    const n = Number(t.replace(",", "."));
    return Number.isFinite(n) && n >= 0 ? n * factor : null;
  }

  const filterSport = $derived((sportSub.split("/")[0] || "") as Sport | "");
  const filterSubSport = $derived(sportSub.split("/")[1] ?? "");

  const activeFilterCount = $derived(
    (kindFilter !== "all" ? 1 : 0) +
      (sportSub ? 1 : 0) +
      (minLenText.trim() || maxLenText.trim() ? 1 : 0) +
      (minDurText.trim() || maxDurText.trim() ? 1 : 0),
  );
  const anyFiltered = $derived(Boolean(searchName.trim() || activeFilterCount > 0 || unconfirmedOnly));

  const unconfirmedCount = $derived(segments.filter((s) => s.confirmed === false).length);
  const routeCount = $derived(segments.filter((s) => Boolean(s.is_route)).length);

  const visibleSegments = $derived(
    filterSegments(segments, {
      ...EMPTY_SEGMENT_FILTER,
      name: searchName,
      sport: filterSport,
      subSport: filterSubSport,
      kind: kindFilter,
      minLengthM: parsePositive(minLenText, lengthUnitFactor),
      maxLengthM: parsePositive(maxLenText, lengthUnitFactor),
      minMeanS: parsePositive(minDurText, 60),
      maxMeanS: parsePositive(maxDurText, 60),
      unconfirmedOnly,
    }),
  );

  // All sub-sports observed on segments (explicit or commonly affiliated) per sport,
  // merged with standard SUB_SPORTS so any custom sub-sport can also be filtered.
  const subSportsBySport = $derived.by(() => {
    const out = Object.fromEntries(
      (Object.keys(SUB_SPORTS) as Sport[]).map((k) => [k, [...SUB_SPORTS[k]]]),
    ) as Record<Sport, string[]>;
    for (const s of segments) {
      for (const sub of [s.sub_sport, s.common_sub_sport]) {
        if (sub && !out[s.sport].includes(sub)) out[s.sport].push(sub);
      }
    }
    return out;
  });

  function clearFilters() {
    searchName = "";
    kindFilter = "all";
    sportSub = "";
    minLenText = "";
    maxLenText = "";
    minDurText = "";
    maxDurText = "";
    unconfirmedOnly = false;
  }

  $effect(() => {
    void $dataVersion;
    api
      .segmentsList()
      .then((s) => {
        segments = s;
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const selected = $derived(segments.find((s) => s.id === $selectedSegment) ?? null);

  $effect(() => {
    pendingSport = selected ? selected.sport : null;
  });

  const selectedSubSports = $derived.by(() => {
    if (!selected) return [];
    const base = [...SUB_SPORTS[selected.sport]];
    for (const sub of [selected.sub_sport, selected.common_sub_sport]) {
      if (sub && !base.includes(sub)) base.push(sub);
    }
    return base;
  });

  async function confirmSelected() {
    if (!selected) return;
    confirming = true;
    try {
      await api.segmentsConfirm(selected.id, pendingSport ?? selected.sport);
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      confirming = false;
    }
  }

  async function changeSubSport(select: HTMLSelectElement) {
    if (!selected) return;
    const current = selected.sub_sport ?? null;
    let next: string | null = select.value || null;
    if (next === OTHER_SUB_SPORT) {
      const typed = (await askText("Sub-sport, e.g. commuting"))?.trim();
      next = typed ? subSportKey(typed) : current;
    }
    if (next === current) {
      select.value = current ?? "";
      return;
    }
    try {
      await api.segmentsSetSubSport(selected.id, next);
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // A new segment starts with every effort shown and ticked.
  $effect(() => {
    void $selectedSegment;
    effortChoice.set(NO_CHOICE);
  });

  // Rebuild the chart context only when what charts see changes, not on
  // rename or new effort count.
  const info = $derived(selected ? `${selected.id}|${selected.sport}` : "");
  const ctx = $derived.by(() => {
    void $units;
    if (!info) return null;
    const [id, sport] = info.split("|");
    return makeContext({ activity: null, range: null, season: null, segment: { id: Number(id), sport: sport as Sport } });
  });

  async function rename() {
    if (!selected) return;
    const name = await askText(selected.is_route ? "Route name" : "Segment name", selected.name);
    if (name && name !== selected.name) {
      await api.segmentsRename(selected.id, name).catch((e) => (error = errorMessage(e)));
      bumpData();
    }
  }

  async function remove() {
    if (!selected || !(await askConfirm(`Delete the ${selected.is_route ? "route" : "segment"} “${selected.name}” and its efforts?`, { action: "Delete", danger: true }))) return;
    await api.segmentsDelete(selected.id).catch((e) => (error = errorMessage(e)));
    selectedSegment.set(null);
    bumpData();
  }

  function rematch() {
    if (selected) api.segmentsRematch(selected.id).catch((e) => (error = errorMessage(e)));
  }

  /** Selects the segment `by` places down the list. */
  function step(by: number) {
    const next = visibleSegments[visibleSegments.findIndex((s) => s.id === $selectedSegment) + by];
    if (next) selectedSegment.set(next.id);
  }

  onMount(() =>
    onActions({
      "segment-next": () => step(1),
      "segment-previous": () => step(-1),
      "segment-rename": rename,
      "segment-rematch": rematch,
      "segment-delete": remove,
    }),
  );
</script>

<SplitView name="segments" width={320}>
  {#snippet side()}
    <div class="side-wrap">
      <div class="side-filters">
        <div class="row search-row">
          <input
            class="grow"
            type="search"
            placeholder="Filter segments & routes…"
            bind:value={searchName}
            aria-label="Filter segments by name"
          />
          <button
            type="button"
            class="mini"
            class:active-filter={filtersOpen || activeFilterCount > 0}
            onclick={() => (filtersOpen = !filtersOpen)}
            title="Show or hide segment filters"
          >
            Filters{activeFilterCount > 0 ? ` (${activeFilterCount})` : ""}
          </button>
        </div>

        <div class="row quick-row">
          <div class="kind-tabs" role="group" aria-label="Segment type">
            <button type="button" class="mini" class:active={kindFilter === "all"} onclick={() => (kindFilter = "all")}>
              All ({segments.length})
            </button>
            <button type="button" class="mini" class:active={kindFilter === "segments"} onclick={() => (kindFilter = "segments")}>
              Segments ({segments.length - routeCount})
            </button>
            <button type="button" class="mini" class:active={kindFilter === "routes"} onclick={() => (kindFilter = "routes")}>
              Routes ({routeCount})
            </button>
          </div>
          <span class="grow"></span>
          <button
            type="button"
            class="mini"
            onclick={() => (discoverOpen = true)}
            title="Scan GPS activities and propose full-route segments"
          >Discover routes…</button>
        </div>

        {#if filtersOpen}
          <div class="filter-drawer">
            <select bind:value={sportSub} aria-label="Filter by sport or sub-sport">
              <option value="">All sports &amp; sub-sports</option>
              {#each Object.entries(SPORT_LABELS) as [key, label] (key)}
                {@const subs = subSportsBySport[key as Sport]}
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
            <div class="range-row">
              <span class="muted">Length ({lengthUnitLabel})</span>
              <input type="number" min="0" step="0.5" placeholder="min" bind:value={minLenText} aria-label="Minimum length" />
              <span class="muted">–</span>
              <input type="number" min="0" step="0.5" placeholder="max" bind:value={maxLenText} aria-label="Maximum length" />
            </div>
            <div class="range-row">
              <span class="muted">Mean (min)</span>
              <input type="number" min="0" step="1" placeholder="min" bind:value={minDurText} aria-label="Minimum mean duration in minutes" />
              <span class="muted">–</span>
              <input type="number" min="0" step="1" placeholder="max" bind:value={maxDurText} aria-label="Maximum mean duration in minutes" />
            </div>
            {#if anyFiltered}
              <div class="row">
                <span class="grow muted">{visibleSegments.length} of {segments.length} shown</span>
                <button type="button" class="mini" onclick={clearFilters}>Clear</button>
              </div>
            {/if}
          </div>
        {/if}

        {#if unconfirmedCount > 0 || unconfirmedOnly}
          <div class="row unconfirmed-row">
            <button
              type="button"
              class="grow unconfirmed-filter"
              class:active={unconfirmedOnly}
              onclick={() => (unconfirmedOnly = !unconfirmedOnly)}
            >
              Needs confirmation ({unconfirmedCount})
            </button>
            <button type="button" class="mini" onclick={() => runAction("segments-review")}>Review…</button>
          </div>
        {/if}
      </div>

      <ul>
        {#each visibleSegments as s (s.id)}
          {@const effSub = effectiveSubSport(s)}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
          <li
            class:selected={$selectedSegment === s.id}
            class:unconfirmed={s.confirmed === false}
            onclick={() => selectedSegment.set(s.id)}
          >
            <div class="row item-top">
              <b class="grow">{s.name}</b>
              {#if s.is_route}<span class="route-badge">route</span>{/if}
              {#if s.confirmed === false}<span class="badge">suggested</span>{/if}
            </div>
            <div class="muted item-meta">
              {SPORT_LABELS[s.sport]}{#if effSub} · {subSportLabel(effSub)}{/if} · {distance(s.length_m, $units, 2)} · {s.avg_grade.toFixed(1)}% · {s.effort_count} efforts{#if s.mean_s} · avg {duration(s.mean_s)}{:else if s.best_s} · best {duration(s.best_s)}{/if}
            </div>
          </li>
        {:else}
          <li class="muted">
            {#if anyFiltered}
              No segments match the current filters.
            {:else}
              No segments yet. Brush a stretch on an activity's plot and choose “Create segment”, or use “Discover routes…”.
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/snippet}
  <section class="main">
    {#if error}<p class="error">{error}</p>{/if}
    {#if selected && ctx}
      <header class="row">
        {#if selected.is_route}<span class="route-badge">route</span>{/if}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <h2 class="grow" title="Click to rename" onclick={rename}>{selected.name}</h2>
        <select
          title={selected.sub_sport
            ? `Explicit sub-sport: ${subSportLabel(selected.sub_sport)}`
            : selected.common_sub_sport
              ? `No explicit sub-sport (most common effort: ${subSportLabel(selected.common_sub_sport)})`
              : "Assign a sub-sport to this segment"}
          aria-label="Segment sub-sport"
          value={selected.sub_sport ?? ""}
          onchange={(e) => changeSubSport(e.target as HTMLSelectElement)}
        >
          <option value="">
            {selected.common_sub_sport ? `Auto (${subSportLabel(selected.common_sub_sport)})` : "No sub-sport"}
          </option>
          {#each selectedSubSports as sub (sub)}
            <option value={sub}>{subSportLabel(sub)}</option>
          {/each}
          <option value={OTHER_SUB_SPORT}>Other…</option>
        </select>
        <span class="muted">
          {SPORT_LABELS[selected.sport]} · {distance(selected.length_m, $units, 2)} · ↑ {elevation(selected.gain_m, $units)} · {selected.avg_grade.toFixed(1)}%{#if selected.mean_s} · avg {duration(selected.mean_s)}{/if}
        </span>
        <button onclick={rename}>Rename</button>
        <button onclick={rematch}>Rematch</button>
        <button class="danger" onclick={remove}>Delete</button>
      </header>
      {#if selected.confirmed === false}
        <div class="confirm-banner row">
          <strong class="grow">Imported segment — confirm suggested sport:</strong>
          <select
            aria-label="Segment sport"
            value={pendingSport ?? selected.sport}
            disabled={confirming}
            onchange={(e) => (pendingSport = (e.target as HTMLSelectElement).value as Sport)}
          >
            {#each Object.entries(SPORT_LABELS) as [key, label] (key)}
              <option value={key}>{label}</option>
            {/each}
          </select>
          <button class="primary" disabled={confirming} onclick={confirmSelected}>Confirm</button>
        </div>
      {/if}
      <PageView tab="segments" {ctx} version={$dataVersion} />
    {:else}
      <p class="muted">Select a segment or route.</p>
    {/if}
  </section>
</SplitView>

{#if discoverOpen}
  <RouteDiscoveryDialog onclose={() => (discoverOpen = false)} />
{/if}

<style>
  .side-wrap {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .side-filters {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-bottom: 1px solid var(--border);
  }
  .search-row,
  .quick-row,
  .unconfirmed-row {
    gap: 5px;
    align-items: center;
    flex-wrap: wrap;
  }
  .kind-tabs {
    display: inline-flex;
    gap: 2px;
  }
  .kind-tabs button.active {
    background: var(--selection);
    border-color: var(--accent);
    font-weight: 600;
  }
  .active-filter {
    border-color: var(--accent);
    background: var(--selection);
    font-weight: 600;
  }
  .filter-drawer {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel-2, rgba(128, 128, 128, 0.05));
  }
  .range-row {
    display: grid;
    grid-template-columns: 78px 1fr auto 1fr;
    gap: 4px;
    align-items: center;
    font-size: calc(11.5px * var(--font-scale, 1));
  }
  .range-row input {
    min-width: 0;
    width: 100%;
  }
  .mini {
    padding: 2px 6px;
    font-size: calc(11px * var(--font-scale, 1));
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
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    flex: 1;
    overflow: auto;
  }
  li {
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    cursor: pointer;
  }
  li.unconfirmed {
    box-shadow: inset 3px 0 0 #d97706;
    background: rgba(245, 158, 11, 0.08);
  }
  li.selected {
    background: var(--selection);
  }
  .item-top {
    gap: 5px;
    align-items: center;
  }
  .item-meta {
    font-size: calc(11.5px * var(--font-scale, 1));
    margin-top: 2px;
  }
  .badge {
    font-size: 0.78em;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid #d97706;
    background: rgba(245, 158, 11, 0.18);
    color: #b45309;
    font-weight: 600;
  }
  .route-badge {
    font-size: 0.76em;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid #2563eb;
    background: rgba(37, 99, 235, 0.14);
    color: #1d4ed8;
    font-weight: 600;
    flex-shrink: 0;
  }
  .confirm-banner {
    margin: 0 4px;
    padding: 8px 10px;
    gap: 8px;
    border: 1.5px solid #d97706;
    border-radius: 6px;
    background: rgba(245, 158, 11, 0.12);
    color: #b45309;
  }
  .main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    /* The page view fills what is left and fits its tiles to it. */
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  header {
    padding: 4px 4px 0;
    gap: 6px;
    flex-wrap: wrap;
    align-items: center;
  }
  h2 {
    margin: 0;
    font-size: calc(17px * var(--font-scale, 1));
    cursor: text;
  }
</style>
