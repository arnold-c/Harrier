<script lang="ts">
  // Season pane: rolling ranges and seasons (selecting one sets the shared
  // range), events, and the entry point to CP fitting.
  import { onMount, tick } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import { onActions } from "../../app/actions";
  import type { Event, EventKind, Priority, Season, SeasonKind, Sport } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import { canReparent, flattenSeasonTree, reorderSibling, stepSeason } from "../../lib/seasons";
  import {
    ROLLING,
    bumpData,
    customDateRange,
    customRanges,
    dataVersion,
    defaultOverviewRange,
    hasUserPickedRange,
    rangeChoice,
    resolveCustomRange,
    resolveDefaultOverviewRange,
    rolling,
    seasonsReversed,
    selectRangeChoice,
  } from "../../state/context";
  import type { CustomRangeDef } from "../../state/context";
  import { activeOverlay, closeOverlay, openOverlay, replaceRangeChoice } from "../../state/history";
  import { openActivity } from "../../layout/context";
  import { groupViews } from "../../state/groups";
  import ActivityLinkPicker from "./ActivityLinkPicker.svelte";
  import SeasonGanttModal from "./SeasonGanttModal.svelte";

  let { onfitcp, oncptimeline }: { onfitcp: () => void; oncptimeline?: () => void } = $props();

  let seasons = $state<Season[]>([]);
  let events = $state<Event[]>([]);
  let error = $state<string | null>(null);
  let editingSeason = $state<Season | null>(null);
  let editingEvent = $state<Event | null>(null);
  let draggedSeasonId = $state<number | null>(null);
  let dropTargetId = $state<number | "root" | null>(null);
  let editingCustomRange = $state<{
    id: string | null;
    name: string;
    kind: "rolling" | "fixed";
    days: number;
    from: string;
    to: string;
  } | null>(null);
  let seasonsListEl: HTMLUListElement | undefined = $state();
  let orderTouched = false;
  let quickFrom = $state($rangeChoice.range.from);
  let quickTo = $state($rangeChoice.range.to);

  $effect(() => {
    quickFrom = $rangeChoice.range.from;
    quickTo = $rangeChoice.range.to;
  });

  function applyQuickCustom() {
    if (!quickFrom || !quickTo) return;
    selectRangeChoice(customDateRange(quickFrom, quickTo, "Custom range"));
  }

  function newCustomRange() {
    editingCustomRange = {
      id: null,
      name: "",
      kind: "fixed",
      days: 90,
      from: quickFrom || today,
      to: quickTo || today,
    };
  }

  function editCustomRange(r: CustomRangeDef) {
    editingCustomRange =
      r.kind === "rolling"
        ? { id: r.id, name: r.name, kind: "rolling", days: r.days, from: quickFrom || today, to: quickTo || today }
        : { id: r.id, name: r.name, kind: "fixed", days: 90, from: r.from, to: r.to };
  }

  function saveCustomRange() {
    if (!editingCustomRange) return;
    const id = editingCustomRange.id ?? `cr-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    const def: CustomRangeDef =
      editingCustomRange.kind === "rolling"
        ? {
            id,
            name: editingCustomRange.name.trim() || `Last ${Math.max(1, Math.round(editingCustomRange.days))} days`,
            kind: "rolling",
            days: Math.max(1, Math.round(editingCustomRange.days)),
          }
        : {
            id,
            name: editingCustomRange.name.trim() || `${editingCustomRange.from} – ${editingCustomRange.to}`,
            kind: "fixed",
            from: editingCustomRange.from <= editingCustomRange.to ? editingCustomRange.from : editingCustomRange.to,
            to: editingCustomRange.from <= editingCustomRange.to ? editingCustomRange.to : editingCustomRange.from,
          };
    customRanges.update((list) => {
      const idx = list.findIndex((x) => x.id === id);
      if (idx >= 0) {
        const next = [...list];
        next[idx] = def;
        return next;
      }
      return [...list, def];
    });
    selectRangeChoice(resolveCustomRange(def));
    editingCustomRange = null;
  }

  function deleteCustomRange(def: CustomRangeDef) {
    const remaining = $customRanges.filter((x) => x.id !== def.id);
    customRanges.set(remaining);
    if ($rangeChoice.type === "custom" && $rangeChoice.id === def.id) {
      selectRangeChoice(resolveDefaultOverviewRange($defaultOverviewRange, seasons, remaining));
    }
  }

  async function load() {
    try {
      seasons = await api.seasonsList();
      events = await api.eventsList(null, null);
      error = null;
      const def = $defaultOverviewRange;
      if (
        !hasUserPickedRange() &&
        def.type === "season" &&
        !($rangeChoice.type === "season" && $rangeChoice.id === def.id)
      ) {
        const resolved = resolveDefaultOverviewRange(def, seasons, $customRanges);
        if (resolved.type === "season") replaceRangeChoice(resolved);
      }
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    load();
  });

  function chooseSeason(s: Season) {
    selectRangeChoice({ type: "season", id: s.id!, name: s.name, range: { from: s.start_date, to: s.end_date } });
  }

  const today = isoDate(new Date());

  function newSeason(parent: Season | null = null) {
    const sibs = seasons.filter((s) => s.parent_id === (parent?.id ?? null));
    const maxOrder = sibs.reduce((m, s) => Math.max(m, s.sort_order ?? 0), 0);
    editingSeason = {
      id: null,
      name: parent ? (parent.kind === "season" ? "Block" : "Phase") : "Season",
      kind: parent ? (parent.kind === "season" ? "block" : "phase") : "season",
      start_date: parent?.start_date ?? today,
      end_date: parent?.end_date ?? today,
      parent_id: parent?.id ?? null,
      colour: parent ? (parent.kind === "season" ? "#59a14f" : "#f28e2b") : "#4e79a7",
      sort_order: maxOrder + 10,
    };
  }

  function toggleSeasonOrder() {
    orderTouched = true;
    const next = !$seasonsReversed;
    seasonsReversed.set(next);
    if (inTauri()) {
      void api.settingsSet("overview_seasons_reversed", next).catch(() => {});
    }
  }

  async function moveSeason(id: number, delta: -1 | 1) {
    const updates = reorderSibling(seasons, id, delta, { reverse: $seasonsReversed });
    if (updates.length === 0) return;
    try {
      await Promise.all(updates.map((s) => api.seasonsUpsert(s)));
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function reparentSeason(seasonId: number, targetParentId: number | null) {
    const s = seasons.find((x) => x.id === seasonId);
    if (!s || s.parent_id === targetParentId) return;
    if (!canReparent(seasons, seasonId, targetParentId)) return;
    const sibs = seasons.filter((x) => x.parent_id === targetParentId);
    const maxOrder = sibs.reduce((m, x) => Math.max(m, x.sort_order ?? 0), 0);
    try {
      await api.seasonsUpsert({ ...s, parent_id: targetParentId, sort_order: maxOrder + 10 });
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveSeason() {
    if (!editingSeason) return;
    try {
      await api.seasonsUpsert(editingSeason);
      editingSeason = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function deleteSeason(s: Season) {
    if (!s.id || !(await askConfirm(`Delete the season “${s.name}”?`, { action: "Delete", danger: true }))) return;
    await api.seasonsDelete(s.id);
    if ($rangeChoice.type === "season" && $rangeChoice.id === s.id) {
      const remaining = seasons.filter((x) => x.id !== s.id);
      selectRangeChoice(resolveDefaultOverviewRange($defaultOverviewRange, remaining, $customRanges));
    }
    bumpData();
  }

  function newEvent() {
    editingEvent = { id: null, date: today, name: "", kind: "race", priority: "A", sport: null, activity_id: null, group_id: null, notes: "" };
  }

  /** The activity an event opens: its group's combined activity, else its own. */
  function linkedId(e: Event): number | null {
    const g = e.group_id ? $groupViews.find((v) => v.group.id === e.group_id) : null;
    return g?.group.combined_id ?? e.activity_id;
  }

  async function saveEvent() {
    if (!editingEvent?.name.trim()) return;
    try {
      await api.eventsUpsert(editingEvent);
      editingEvent = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function deleteEvent(e: Event) {
    if (!e.id || !(await askConfirm(`Delete “${e.name}”?`, { action: "Delete", danger: true }))) return;
    await api.eventsDelete(e.id);
    bumpData();
  }

  /** Selects the season `by` places down the displayed tree; does nothing past either end. */
  function step(by: -1 | 1) {
    const currentId = $rangeChoice.type === "season" ? $rangeChoice.id : null;
    const next = stepSeason(seasonRows, currentId, by);
    if (!next) return;
    chooseSeason(next);
    void tick().then(() => {
      seasonsListEl?.querySelector<HTMLElement>(`li[data-season-id="${next.id}"]`)?.scrollIntoView({ block: "nearest" });
    });
  }

  onMount(() => {
    if (inTauri()) {
      void api
        .settingsGet("overview_seasons_reversed")
        .then((v) => {
          if (!orderTouched && typeof v === "boolean") seasonsReversed.set(v);
        })
        .catch(() => {});
    }
    return onActions({
      "season-next": () => step(1),
      "season-previous": () => step(-1),
      "season-reverse-order": toggleSeasonOrder,
      "season-new": () => newSeason(),
      "event-new": newEvent,
    });
  });

  const KINDS: SeasonKind[] = ["season", "block", "phase"];
  const EVENT_KINDS: EventKind[] = ["race", "target", "test", "illness", "travel", "other"];
  const PRIORITIES: Priority[] = ["A", "B", "C"];
  const seasonRows = $derived(flattenSeasonTree(seasons, { reverse: $seasonsReversed }));
  const parentOptions = $derived.by(() => {
    const curId = editingSeason?.id ?? null;
    return seasonRows.filter((r) => r.season.id !== null && (curId === null || canReparent(seasons, curId, r.season.id)));
  });
</script>

<div class="pane">
  {#if error}<p class="error">{error}</p>{/if}
  <div class="row"><h4 class="grow">Range</h4><button onclick={newCustomRange} title="Save a custom range">＋</button></div>
  <ul>
    {#each ROLLING as r (r.key)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        class:selected={$rangeChoice.type === "rolling" && $rangeChoice.key === r.key}
        onclick={() => selectRangeChoice(rolling(r.key))}
      >
        {r.name}
      </li>
    {/each}
    {#each $customRanges as cr (cr.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        class="row"
        class:selected={$rangeChoice.type === "custom" && $rangeChoice.id === cr.id}
        onclick={() => selectRangeChoice(resolveCustomRange(cr))}
      >
        <span class="grow">
          {cr.name}
          <span class="muted">{cr.kind === "rolling" ? `${cr.days}d` : ""}</span>
        </span>
        <button class="mini" onclick={(e) => { e.stopPropagation(); editCustomRange(cr); }} title="Edit">✎</button>
        <button class="mini danger" onclick={(e) => { e.stopPropagation(); deleteCustomRange(cr); }} title="Delete">✕</button>
      </li>
    {/each}
  </ul>
  <div class="custom-quick">
    <div class="quick-dates">
      <input type="date" bind:value={quickFrom} aria-label="Custom range start" />
      <input type="date" bind:value={quickTo} aria-label="Custom range end" />
    </div>
    <button onclick={applyQuickCustom}>Apply range</button>
  </div>

  <div class="row seasons-head">
    <h4 class="grow">Seasons</h4>
    <button
      class="order-btn"
      class:active={$seasonsReversed}
      aria-pressed={$seasonsReversed}
      aria-label="Reverse season order"
      onclick={toggleSeasonOrder}
      title={$seasonsReversed
        ? "Season order reversed (most recent at top) — click to restore original order"
        : "Reverse season order (show most recent at top)"}
    >
      {$seasonsReversed ? "↓↑" : "↑↓"}
    </button>
    <button onclick={() => openOverlay({ kind: "season-gantt" })} title="View seasons/blocks Gantt timeline">Timeline</button>
    <button onclick={() => newSeason()} title="New season">＋</button>
  </div>
  {#if draggedSeasonId !== null}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="root-drop"
      class:drop-over={dropTargetId === "root"}
      ondragover={(e) => {
        e.preventDefault();
        dropTargetId = "root";
      }}
      ondragleave={() => {
        if (dropTargetId === "root") dropTargetId = null;
      }}
      ondrop={(e) => {
        e.preventDefault();
        if (draggedSeasonId !== null) void reparentSeason(draggedSeasonId, null);
        draggedSeasonId = null;
        dropTargetId = null;
      }}
    >
      Drop here to move to top level
    </div>
  {/if}
  <ul bind:this={seasonsListEl}>
    {#each seasonRows as row (row.season.id ?? row.season.name)}
      {@const s = row.season}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        data-season-id={s.id ?? undefined}
        class="row"
        style:padding-left="{6 + row.depth * 14}px"
        class:selected={$rangeChoice.type === "season" && $rangeChoice.id === s.id}
        class:drop-over={dropTargetId === s.id}
        draggable={s.id !== null}
        ondragstart={() => (draggedSeasonId = s.id)}
        ondragend={() => {
          draggedSeasonId = null;
          dropTargetId = null;
        }}
        ondragover={(e) => {
          if (draggedSeasonId !== null && s.id !== null && canReparent(seasons, draggedSeasonId, s.id)) {
            e.preventDefault();
            dropTargetId = s.id;
          }
        }}
        ondragleave={() => {
          if (dropTargetId === s.id) dropTargetId = null;
        }}
        ondrop={(e) => {
          e.preventDefault();
          if (draggedSeasonId !== null && s.id !== null) void reparentSeason(draggedSeasonId, s.id);
          draggedSeasonId = null;
          dropTargetId = null;
        }}
        onclick={() => chooseSeason(s)}
      >
        <span class="swatch" style:background={s.colour}></span>
        <span class="grow">
          {s.name}
          <span class="muted">{s.kind !== "season" ? s.kind : ""}</span>
          {#if row.overlaps.length > 0}
            <span class="ov-dot" title={`Overlaps: ${row.overlaps.map((o) => o.withName).join(", ")}`}>●</span>
          {/if}
        </span>
        {#if row.siblingIndex > 0}
          <button class="mini" onclick={(e) => { e.stopPropagation(); if (s.id !== null) void moveSeason(s.id, -1); }} title="Move up">↑</button>
        {/if}
        {#if row.siblingIndex < row.siblingCount - 1}
          <button class="mini" onclick={(e) => { e.stopPropagation(); if (s.id !== null) void moveSeason(s.id, 1); }} title="Move down">↓</button>
        {/if}
        <button class="mini" onclick={(e) => { e.stopPropagation(); newSeason(s); }} title="Add a block/phase inside">＋</button>
        <button class="mini" onclick={(e) => { e.stopPropagation(); editingSeason = { ...s }; }} title="Edit">✎</button>
        <button class="mini danger" onclick={(e) => { e.stopPropagation(); deleteSeason(s); }} title="Delete">✕</button>
      </li>
    {:else}
      <li class="muted">No seasons yet.</li>
    {/each}
  </ul>

  <div class="row"><h4 class="grow">Events</h4><button onclick={newEvent}>＋</button></div>
  <ul>
    {#each events as e (e.id)}
      <li class="row">
        <span class="prio prio-{e.priority ?? 'C'}">{e.priority ?? ""}</span>
        <span class="grow">{e.name} <span class="muted">{e.date} · {e.kind}</span></span>
        {#if linkedId(e) !== null}
          {@const id = linkedId(e)!}
          <button class="mini" onclick={() => openActivity(id)} title="Open the linked activity">↗</button>
        {/if}
        <button class="mini" onclick={() => (editingEvent = { ...e })}>✎</button>
        <button class="mini danger" onclick={() => deleteEvent(e)}>✕</button>
      </li>
    {:else}
      <li class="muted">No events yet.</li>
    {/each}
  </ul>

  <h4>Critical power</h4>
  <div class="row cp-actions">
    <button class="primary" onclick={onfitcp}>Fit CP…</button>
    {#if oncptimeline}
      <button onclick={oncptimeline} title="View and choose which CP fits are active across time">CP timeline…</button>
    {/if}
  </div>
</div>

{#if editingCustomRange}
  <div class="modal-backdrop" use:escapeClose={() => (editingCustomRange = null)}>
    <div class="modal form">
      <h3>{editingCustomRange.id ? "Edit" : "New"} custom range</h3>
      <label>Name <input bind:value={editingCustomRange.name} placeholder="e.g. Spring Build or Last 90 days" /></label>
      <label>Type
        <select bind:value={editingCustomRange.kind}>
          <option value="fixed">Fixed dates</option>
          <option value="rolling">Rolling (ending today)</option>
        </select>
      </label>
      {#if editingCustomRange.kind === "rolling"}
        <label>Days <input type="number" min="1" max="3650" bind:value={editingCustomRange.days} /></label>
      {:else}
        <label>Start <input type="date" bind:value={editingCustomRange.from} /></label>
        <label>End <input type="date" bind:value={editingCustomRange.to} /></label>
      {/if}
      <div class="row">
        <span class="grow"></span>
        <button onclick={() => (editingCustomRange = null)}>Cancel</button>
        <button class="primary" onclick={saveCustomRange}>Save</button>
      </div>
    </div>
  </div>
{/if}

{#if $activeOverlay?.kind === "season-gantt"}
  <SeasonGanttModal
    {seasons}
    {events}
    reversed={$seasonsReversed}
    ontogglereverse={toggleSeasonOrder}
    onclose={closeOverlay}
    onselect={(s) => chooseSeason(s)}
    onedit={(s) => (editingSeason = { ...s })}
    onnewchild={(p) => newSeason(p)}
    onnewroot={() => newSeason(null)}
    onmove={(id, d) => void moveSeason(id, d)}
  />
{/if}

{#if editingSeason}
  <div class="modal-backdrop" use:escapeClose={() => (editingSeason = null)}>
    <div class="modal form">
      <h3>{editingSeason.id ? "Edit" : "New"} {editingSeason.kind}</h3>
      <label>Name <input bind:value={editingSeason.name} /></label>
      <label>Kind
        <select bind:value={editingSeason.kind}>{#each KINDS as k (k)}<option value={k}>{k}</option>{/each}</select>
      </label>
      <label>Parent
        <select
          value={editingSeason.parent_id === null ? "" : String(editingSeason.parent_id)}
          onchange={(e) => {
            if (!editingSeason) return;
            const v = (e.target as HTMLSelectElement).value;
            editingSeason.parent_id = v ? Number(v) : null;
          }}
        >
          <option value="">(Top level)</option>
          {#each parentOptions as opt (opt.season.id)}
            <option value={String(opt.season.id)}>
              {"\u00A0".repeat(opt.depth * 3)}{opt.season.name} ({opt.season.kind})
            </option>
          {/each}
        </select>
      </label>
      <label>Start <input type="date" bind:value={editingSeason.start_date} /></label>
      <label>End <input type="date" bind:value={editingSeason.end_date} /></label>
      <label>Colour <input type="color" bind:value={editingSeason.colour} /></label>
      <div class="row"><span class="grow"></span><button onclick={() => (editingSeason = null)}>Cancel</button><button class="primary" onclick={saveSeason}>Save</button></div>
    </div>
  </div>
{/if}

{#if editingEvent}
  <div class="modal-backdrop" use:escapeClose={() => (editingEvent = null)}>
    <div class="modal form">
      <h3>{editingEvent.id ? "Edit" : "New"} event</h3>
      <label>Name <input bind:value={editingEvent.name} /></label>
      <label>Date <input type="date" bind:value={editingEvent.date} /></label>
      <label>Kind
        <select bind:value={editingEvent.kind}>{#each EVENT_KINDS as k (k)}<option value={k}>{k}</option>{/each}</select>
      </label>
      <label>Priority
        <select bind:value={editingEvent.priority}>
          <option value={null}>–</option>
          {#each PRIORITIES as p (p)}<option value={p}>{p}</option>{/each}
        </select>
      </label>
      <label>Sport
        <select bind:value={editingEvent.sport}>
          <option value={null}>Any</option>
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
        </select>
      </label>
      <label>
        Linked activity
        <ActivityLinkPicker date={editingEvent.date} bind:value={editingEvent.activity_id} bind:group={editingEvent.group_id} />
      </label>
      <label>Notes <textarea rows="3" bind:value={editingEvent.notes}></textarea></label>
      <div class="row"><span class="grow"></span><button onclick={() => (editingEvent = null)}>Cancel</button><button class="primary" onclick={saveEvent}>Save</button></div>
    </div>
  </div>
{/if}

<style>
  .pane {
    padding: 8px;
    overflow: auto;
    height: 100%;
  }
  h4 {
    margin: 12px 0 4px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    padding: 3px 6px;
    border-radius: 5px;
    cursor: pointer;
  }
  li.selected {
    background: var(--selection);
    font-weight: 600;
  }
  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 2px;
  }
  .mini {
    padding: 0 5px;
    font-size: calc(11px * var(--font-scale, 1));
    visibility: hidden;
  }
  li:hover .mini {
    visibility: visible;
  }
  .prio {
    width: 18px;
    text-align: center;
    font-weight: 700;
  }
  .prio-A {
    color: var(--danger);
  }
  .form label {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px;
    margin-bottom: 6px;
    align-items: center;
  }
  .custom-quick {
    margin-top: 6px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .quick-dates {
    display: grid;
    grid-template-columns: 1fr;
    gap: 4px;
  }
  .quick-dates input {
    width: 100%;
    font-size: 12px;
  }
  .root-drop {
    border: 1px dashed var(--border);
    border-radius: 5px;
    padding: 4px 6px;
    font-size: 11px;
    text-align: center;
    color: var(--muted);
    margin-bottom: 4px;
  }
  .drop-over {
    outline: 1.5px dashed var(--accent);
    background: var(--selection);
  }
  .ov-dot {
    color: #e15759;
    font-size: 10px;
    margin-left: 3px;
  }
  .cp-actions {
    gap: 6px;
    flex-wrap: wrap;
  }
  .seasons-head {
    gap: 5px;
  }
  .order-btn {
    padding: 3px 7px;
  }
  .order-btn.active {
    border-color: var(--accent);
    background: var(--selection);
    font-weight: 600;
  }
</style>
