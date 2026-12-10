<script lang="ts">
  // Season pane: rolling ranges and seasons (selecting one sets the shared
  // range), events, and the entry point to CP fitting.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import { onActions } from "../../app/actions";
  import type { Event, EventKind, Priority, Season, SeasonKind, Sport } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import {
    ROLLING,
    bumpData,
    customDateRange,
    customRanges,
    dataVersion,
    rangeChoice,
    resolveCustomRange,
    rolling,
  } from "../../state/context";
  import type { CustomRangeDef } from "../../state/context";

  let { onfitcp }: { onfitcp: () => void } = $props();

  let seasons = $state<Season[]>([]);
  let events = $state<Event[]>([]);
  let error = $state<string | null>(null);
  let editingSeason = $state<Season | null>(null);
  let editingEvent = $state<Event | null>(null);
  let editingCustomRange = $state<{
    id: string | null;
    name: string;
    kind: "rolling" | "fixed";
    days: number;
    from: string;
    to: string;
  } | null>(null);
  let quickFrom = $state($rangeChoice.range.from);
  let quickTo = $state($rangeChoice.range.to);

  $effect(() => {
    quickFrom = $rangeChoice.range.from;
    quickTo = $rangeChoice.range.to;
  });

  function applyQuickCustom() {
    if (!quickFrom || !quickTo) return;
    rangeChoice.set(customDateRange(quickFrom, quickTo, "Custom range"));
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
    rangeChoice.set(resolveCustomRange(def));
    editingCustomRange = null;
  }

  function deleteCustomRange(def: CustomRangeDef) {
    customRanges.update((list) => list.filter((x) => x.id !== def.id));
    if ($rangeChoice.type === "custom" && $rangeChoice.id === def.id) {
      rangeChoice.set(rolling("6w"));
    }
  }

  async function load() {
    try {
      seasons = await api.seasonsList();
      events = await api.eventsList(null, null);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    load();
  });

  function chooseSeason(s: Season) {
    rangeChoice.set({ type: "season", id: s.id!, name: s.name, range: { from: s.start_date, to: s.end_date } });
  }

  const today = isoDate(new Date());

  function newSeason(parent: Season | null = null) {
    editingSeason = {
      id: null,
      name: parent ? "Block" : "Season",
      kind: parent ? "block" : "season",
      start_date: parent?.start_date ?? today,
      end_date: parent?.end_date ?? today,
      parent_id: parent?.id ?? null,
      colour: parent ? "#59a14f" : "#4e79a7",
    };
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
    if ($rangeChoice.type === "season" && $rangeChoice.id === s.id) rangeChoice.set(rolling("6w"));
    bumpData();
  }

  function newEvent() {
    editingEvent = { id: null, date: today, name: "", kind: "race", priority: "A", sport: null, activity_id: null, notes: "" };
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

  onMount(() => onActions({ "season-new": () => newSeason(), "event-new": newEvent }));

  const KINDS: SeasonKind[] = ["season", "block", "phase"];
  const EVENT_KINDS: EventKind[] = ["race", "target", "test", "illness", "travel", "other"];
  const PRIORITIES: Priority[] = ["A", "B", "C"];
  const top = $derived(seasons.filter((s) => s.parent_id === null));
  const children = (id: number | null) => seasons.filter((s) => s.parent_id === id && id !== null);
</script>

{#snippet item(s: Season, depth: number)}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <li
    class="row"
    style:padding-left="{6 + depth * 14}px"
    class:selected={$rangeChoice.type === "season" && $rangeChoice.id === s.id}
    onclick={() => chooseSeason(s)}
  >
    <span class="swatch" style:background={s.colour}></span>
    <span class="grow">{s.name} <span class="muted">{s.kind !== "season" ? s.kind : ""}</span></span>
    <button class="mini" onclick={(e) => { e.stopPropagation(); newSeason(s); }} title="Add a block inside">＋</button>
    <button class="mini" onclick={(e) => { e.stopPropagation(); editingSeason = { ...s }; }} title="Edit">✎</button>
    <button class="mini danger" onclick={(e) => { e.stopPropagation(); deleteSeason(s); }} title="Delete">✕</button>
  </li>
  {#each children(s.id) as c (c.id)}
    {@render item(c, depth + 1)}
  {/each}
{/snippet}

<div class="pane">
  {#if error}<p class="error">{error}</p>{/if}
  <div class="row"><h4 class="grow">Range</h4><button onclick={newCustomRange} title="Save a custom range">＋</button></div>
  <ul>
    {#each ROLLING as r (r.key)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        class:selected={$rangeChoice.type === "rolling" && $rangeChoice.key === r.key}
        onclick={() => rangeChoice.set(rolling(r.key))}
      >
        {r.name}
      </li>
    {/each}
    {#each $customRanges as cr (cr.id)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        class="row"
        class:selected={$rangeChoice.type === "custom" && $rangeChoice.id === cr.id}
        onclick={() => rangeChoice.set(resolveCustomRange(cr))}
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

  <div class="row"><h4 class="grow">Seasons</h4><button onclick={() => newSeason()}>＋</button></div>
  <ul>
    {#each top as s (s.id)}
      {@render item(s, 0)}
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
        <button class="mini" onclick={() => (editingEvent = { ...e })}>✎</button>
        <button class="mini danger" onclick={() => deleteEvent(e)}>✕</button>
      </li>
    {:else}
      <li class="muted">No events yet.</li>
    {/each}
  </ul>

  <h4>Critical power</h4>
  <button class="primary" onclick={onfitcp}>Fit CP…</button>
</div>

{#if editingCustomRange}
  <div class="modal-backdrop">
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

{#if editingSeason}
  <div class="modal-backdrop">
    <div class="modal form">
      <h3>{editingSeason.id ? "Edit" : "New"} {editingSeason.kind}</h3>
      <label>Name <input bind:value={editingSeason.name} /></label>
      <label>Kind
        <select bind:value={editingSeason.kind}>{#each KINDS as k (k)}<option value={k}>{k}</option>{/each}</select>
      </label>
      <label>Start <input type="date" bind:value={editingSeason.start_date} /></label>
      <label>End <input type="date" bind:value={editingSeason.end_date} /></label>
      <label>Colour <input type="color" bind:value={editingSeason.colour} /></label>
      <div class="row"><span class="grow"></span><button onclick={() => (editingSeason = null)}>Cancel</button><button class="primary" onclick={saveSeason}>Save</button></div>
    </div>
  </div>
{/if}

{#if editingEvent}
  <div class="modal-backdrop">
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
      <label>Linked activity id <input type="number" bind:value={editingEvent.activity_id} /></label>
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
</style>
