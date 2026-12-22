<script lang="ts">
  // Segments tab: filterable list of segments & full-activity routes on the left
  // (name or place, kind, (sub)sport, place, length, mean duration), route
  // discovery dialog, and the selected segment's header (with editable
  // sub-sport) and pages on the right. A selected route opens a nested sidebar
  // of the segments ridden along it, to drill down into each. Shift- and
  // Cmd-clicks pick several in the list; right-clicking offers to delete
  // them.
  import { onMount, untrack } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import { onActions, runAction } from "../../app/actions";
  import type { RouteSegmentLink, SegmentInfo, Sport } from "../../api/client";
  import { askConfirm, askText, notify } from "../../lib/ask";
  import { deleteEach, deleteQuestion, nextAfterRemoving } from "../../lib/deleting";
  import { pickAfterClick } from "../../lib/groups";
  import ContextMenu from "../../app/ContextMenu.svelte";
  import { NO_CHOICE } from "../../lib/efforts";
  import {
    SPORT_LABELS,
    SUB_SPORTS,
    distance,
    duration,
    elevation,
    placeName,
    placeRegion,
    placesSummary,
    subSportKey,
    subSportLabel,
  } from "../../lib/format";
  import {
    EMPTY_SEGMENT_FILTER,
    effectiveSubSport,
    filterSegments,
    routeSegments,
    segmentPlaces,
    type SegmentKindFilter,
  } from "../../lib/segments";
  import { makeContext } from "../../layout/context";
  import PageView from "../../layout/PageView.svelte";
  import SplitView from "../../layout/SplitView.svelte";
  import { bumpData, dataVersion, effortChoice, selectedSegment, sportUnits, unitPrefs } from "../../state/context";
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
  let placeFilter = $state("");
  let minLenText = $state("");
  let maxLenText = $state("");
  let minDurText = $state("");
  let maxDurText = $state("");
  let unconfirmedOnly = $state(false);

  const filterSport = $derived((sportSub.split("/")[0] || "") as Sport | "");
  const filterSubSport = $derived(sportSub.split("/")[1] ?? "");

  // Lengths are typed in the units of the sport filtered by, if any.
  const filterUnits = $derived($sportUnits(filterSport || null, filterSubSport || null));
  const lengthUnitFactor = $derived(filterUnits === "imperial" ? 1609.344 : 1000);
  const lengthUnitLabel = $derived(filterUnits === "imperial" ? "mi" : "km");

  function parsePositive(text: string, factor: number): number | null {
    const t = text.trim();
    if (!t) return null;
    const n = Number(t.replace(",", "."));
    return Number.isFinite(n) && n >= 0 ? n * factor : null;
  }


  const activeFilterCount = $derived(
    (kindFilter !== "all" ? 1 : 0) +
      (sportSub ? 1 : 0) +
      (placeFilter ? 1 : 0) +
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
      place: placeFilter,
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

  const allPlaces = $derived(segmentPlaces(segments));

  function clearFilters() {
    searchName = "";
    kindFilter = "all";
    sportSub = "";
    placeFilter = "";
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
  const selectedUnits = $derived(selected ? $sportUnits(selected.sport, effectiveSubSport(selected)) : $sportUnits());

  // The route whose segments the nested sidebar lists. Selecting a route opens
  // it; selecting one of its segments drills down and keeps it; selecting any
  // other segment closes it.
  let routeContextId = $state<number | null>(null);
  let routeLinks = $state<RouteSegmentLink[]>([]);
  let routeLinksFor: number | null = null;
  let drillOpen = $state(true);

  $effect(() => {
    const sel = selected;
    if (!sel) return;
    if (sel.is_route) routeContextId = sel.id;
    else if (!untrack(() => routeLinks).some((l) => l.segment_id === sel.id)) routeContextId = null;
  });

  $effect(() => {
    const id = routeContextId;
    void $dataVersion;
    if (id !== routeLinksFor) routeLinks = [];
    routeLinksFor = id;
    if (id === null) return;
    let live = true;
    api
      .segmentsRouteSegments(id)
      .then((links) => {
        if (live) routeLinks = links;
      })
      .catch((e) => (error = errorMessage(e)));
    return () => {
      live = false;
    };
  });

  const routeContext = $derived(segments.find((s) => s.id === routeContextId) ?? null);
  const drillSegments = $derived(routeSegments(routeLinks, segments));
  const drilledIn = $derived(Boolean(routeContext && selected && selected.id !== routeContext.id));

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
  const info = $derived(selected ? `${selected.id}|${selected.sport}|${effectiveSubSport(selected) ?? ""}` : "");
  const ctx = $derived.by(() => {
    void $unitPrefs;
    if (!info) return null;
    const [id, sport, sub] = info.split("|");
    return makeContext({ activity: null, range: null, season: null, segment: { id: Number(id), sport: sport as Sport, sub_sport: sub || null } });
  });

  async function rename() {
    if (!selected) return;
    const name = await askText(selected.is_route ? "Route name" : "Segment name", selected.name);
    if (name && name !== selected.name) {
      await api.segmentsRename(selected.id, name).catch((e) => (error = errorMessage(e)));
      bumpData();
    }
  }

  /** Segments picked with Shift- or Cmd-click; one pick is just the selection. */
  let picked = $state<number[]>([]);
  /** Where a Shift-click's run of rows starts. */
  let anchor: number | null = null;
  let menu = $state<{ x: number; y: number } | null>(null);
  /** The segments a list action applies to: those picked, else the selected one. */
  const chosen = $derived(segments.filter((s) => (picked.length > 0 ? picked.includes(s.id) : s.id === $selectedSegment)));

  /** Selects a row; with Cmd/Ctrl picks it too, with Shift the rows from the last click. */
  function clickRow(e: MouseEvent, id: number) {
    const range = e.shiftKey;
    const next = pickAfterClick(picked, visibleSegments.map((s) => s.id), id, {
      toggle: e.metaKey || e.ctrlKey,
      range,
      anchor,
      selected: $selectedSegment,
    });
    picked = next.length > 1 ? next : [];
    if (!range) anchor = id;
    const shown = next.includes(id) || next.length === 0 ? id : next[next.length - 1];
    if (shown !== $selectedSegment) selectedSegment.set(shown);
  }

  /** Keeps a Shift- or Cmd-click from selecting the rows' text. */
  function pressRow(e: MouseEvent) {
    if (e.shiftKey || e.metaKey || e.ctrlKey) e.preventDefault();
  }

  /** Opens the row's menu, choosing the row unless it is among those picked. */
  function openMenu(e: MouseEvent, id: number) {
    e.preventDefault();
    if (!chosen.some((s) => s.id === id)) {
      picked = [];
      anchor = id;
      selectedSegment.set(id);
    }
    menu = { x: e.clientX, y: e.clientY };
  }

  /** “segment”, “route”, or both, for what is deleted. */
  function nounFor(list: SegmentInfo[]) {
    const routes = list.filter((s) => s.is_route).length;
    if (routes === 0) return { one: "segment", many: "segments" };
    if (routes === list.length) return { one: "route", many: "routes" };
    return { one: "segment", many: "segments and routes" };
  }

  /** Deletes segments and their efforts after asking, then selects the next one left. */
  async function deleteSegments(list: SegmentInfo[]) {
    menu = null;
    if (list.length === 0) return;
    const question = deleteQuestion(list.map((s) => s.name), nounFor(list), { one: "Its efforts go too.", many: "Their efforts go too." });
    if (!(await askConfirm(question, { action: "Delete", danger: true }))) return;
    const rows = visibleSegments.map((s) => s.id);
    const out = await deleteEach(list.map((s) => s.id), (id) => api.segmentsDelete(id), errorMessage);
    picked = [];
    selectedSegment.set(nextAfterRemoving(rows, out.deleted, $selectedSegment));
    if (out.error) error = out.failed === list.length ? out.error : `${out.failed} of ${list.length} not deleted: ${out.error}`;
    else if (out.deleted.length > 1) notify(`Deleted ${out.deleted.length} ${nounFor(list).many}.`);
    bumpData();
  }

  const remove = () => deleteSegments(chosen);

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
            placeholder="Filter by name or place…"
            title="Searches segment and route names and the places they pass"
            bind:value={searchName}
            aria-label="Filter segments by name or place"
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
            <select bind:value={placeFilter} aria-label="Filter by place" title="Only segments and routes passing this place">
              <option value="">Any place</option>
              {#each allPlaces as p (p)}
                <option value={p}>{placeName(p)}{placeRegion(p) ? ` (${placeRegion(p)})` : ""}</option>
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
            class:picked={picked.includes(s.id)}
            class:drill-parent={routeContextId === s.id && $selectedSegment !== s.id}
            class:unconfirmed={s.confirmed === false}
            onmousedown={pressRow}
            onclick={(e) => clickRow(e, s.id)}
            oncontextmenu={(e) => openMenu(e, s.id)}
          >
            <div class="row item-top">
              <b class="grow">{s.name}</b>
              {#if s.is_route}<span class="route-badge">route</span>{/if}
              {#if s.confirmed === false}<span class="badge">suggested</span>{/if}
            </div>
            <div class="muted item-meta">
              {SPORT_LABELS[s.sport]}{#if effSub} · {subSportLabel(effSub)}{/if} · {distance(s.length_m, $sportUnits(s.sport, effSub), 2)} · {s.avg_grade.toFixed(1)}% · {s.effort_count} efforts{#if s.mean_s} · avg {duration(s.mean_s)}{:else if s.best_s} · best {duration(s.best_s)}{/if}
            </div>
            {#if s.places?.length}
              <div class="muted item-meta item-places" title={s.places.join(" → ")}>{placesSummary(s.places)}</div>
            {/if}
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
    {#if routeContext && drillOpen}
      <aside class="route-drill panel" aria-label={`Segments on ${routeContext.name}`}>
        <button
          type="button"
          class="drill-route"
          class:selected={selected?.id === routeContext.id}
          onclick={() => selectedSegment.set(routeContext.id)}
          title="Show the whole route"
        >
          <span class="route-badge">route</span>
          <b>{routeContext.name}</b>
        </button>
        <div class="muted drill-sub">
          {drillSegments.length} segment{drillSegments.length === 1 ? "" : "s"} along this route, in order
        </div>
        <ul>
          {#each drillSegments as { segment, link } (segment.id)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <li
              class:selected={$selectedSegment === segment.id}
              class:unconfirmed={segment.confirmed === false}
              onclick={() => selectedSegment.set(segment.id)}
              oncontextmenu={(e) => openMenu(e, segment.id)}
            >
              <div class="row item-top">
                <b class="grow">{segment.name}</b>
                {#if segment.confirmed === false}<span class="badge">suggested</span>{/if}
              </div>
              <div class="muted item-meta">
                {distance(segment.length_m, $sportUnits(segment.sport, effectiveSubSport(segment)), 2)} · {segment.avg_grade.toFixed(1)}%{#if segment.best_s} · best {duration(segment.best_s)}{/if}
              </div>
              <div class="muted item-meta" title="Route efforts that include this segment, and how far into the route it starts on average">
                on {link.effort_count} of {routeContext.effort_count} · starts at {duration(link.mean_offset_s)}
              </div>
            </li>
          {:else}
            <li class="muted empty">No segments found along this route yet. Brush a stretch on one of its activities to create one.</li>
          {/each}
        </ul>
      </aside>
    {/if}
    <div class="detail">
    {#if error}<p class="error">{error}</p>{/if}
    {#if selected && ctx}
      <header class="row">
        {#if routeContext}
          <button
            type="button"
            class="mini"
            class:active-filter={drillOpen}
            onclick={() => (drillOpen = !drillOpen)}
            title="Show or hide the segments along this route"
            aria-expanded={drillOpen}
          >Segments ({drillSegments.length})</button>
        {/if}
        {#if drilledIn && routeContext}
          <button type="button" class="mini crumb" onclick={() => selectedSegment.set(routeContext.id)} title="Back to the whole route">
            ‹ {routeContext.name}
          </button>
        {/if}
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
          {SPORT_LABELS[selected.sport]} · {distance(selected.length_m, selectedUnits, 2)} · ↑ {elevation(selected.gain_m, selectedUnits)} · {selected.avg_grade.toFixed(1)}%{#if selected.mean_s} · avg {duration(selected.mean_s)}{/if}
        </span>
        <button onclick={rename}>Rename</button>
        <button onclick={rematch}>Rematch</button>
        <button class="danger" onclick={() => deleteSegments(selected ? [selected] : [])}>Delete</button>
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
      {#if selected.places?.length}
        <div class="muted places-line" title={selected.places.join(" → ")}>
          {placesSummary(selected.places)}{#if placeRegion(selected.places[0])} · {placeRegion(selected.places[0])}{/if}
        </div>
      {/if}
      <PageView tab="segments" {ctx} version={$dataVersion} />
    {:else}
      <p class="muted">Select a segment or route.</p>
    {/if}
    </div>
  </section>
</SplitView>

{#if discoverOpen}
  <RouteDiscoveryDialog onclose={() => (discoverOpen = false)} />
{/if}

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} onclose={() => (menu = null)} label="Segment actions">
    {#if chosen.length === 1}
      <button type="button" role="menuitem" onclick={() => { menu = null; rename(); }}>Rename…</button>
      <button type="button" role="menuitem" onclick={() => { menu = null; rematch(); }}>Rematch</button>
    {:else}
      <button type="button" role="menuitem" onclick={() => { menu = null; picked = []; }}>Clear selection</button>
    {/if}
    <hr />
    <button type="button" role="menuitem" class="danger" disabled={chosen.length === 0} onclick={() => deleteSegments(chosen)}>
      {chosen.length > 1 ? `Delete ${chosen.length} ${nounFor(chosen).many}…` : `Delete ${nounFor(chosen).one}…`}
    </button>
  </ContextMenu>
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
  li.picked {
    background: color-mix(in srgb, var(--selection) 70%, transparent);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  li.picked.selected {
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
    overflow: hidden;
    display: flex;
    gap: 8px;
  }
  .detail {
    flex: 1;
    min-width: 0;
    min-height: 0;
    /* The page view fills what is left and fits its tiles to it. */
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .route-drill {
    flex: 0 0 240px;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .drill-route {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 6px;
    padding: 5px 8px;
    text-align: left;
    border-radius: 5px;
  }
  .drill-route b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .drill-route.selected {
    background: var(--selection);
    border-color: var(--accent);
  }
  .drill-sub {
    padding: 0 8px 6px;
    font-size: calc(11px * var(--font-scale, 1));
    border-bottom: 1px solid var(--border);
  }
  li.empty {
    cursor: default;
  }
  li.drill-parent {
    box-shadow: inset 3px 0 0 #2563eb;
    background: rgba(37, 99, 235, 0.07);
  }
  .item-places {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .crumb {
    max-width: 200px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .places-line {
    padding: 0 4px;
    font-size: calc(11.5px * var(--font-scale, 1));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
