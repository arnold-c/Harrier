<script lang="ts">
  // Segments tab: the list on the left, and the selected segment's pages on
  // the right (its map, progression, efforts and overlay by default, as
  // resizable tiles like the activity pages).
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import { onActions, runAction } from "../../app/actions";
  import type { SegmentInfo, Sport } from "../../api/client";
  import { askConfirm, askText } from "../../lib/ask";
  import { NO_CHOICE } from "../../lib/efforts";
  import { SPORT_LABELS, distance, duration, elevation } from "../../lib/format";
  import { makeContext } from "../../layout/context";
  import PageView from "../../layout/PageView.svelte";
  import SplitView from "../../layout/SplitView.svelte";
  import { bumpData, dataVersion, effortChoice, selectedSegment, units } from "../../state/context";

  let segments = $state<SegmentInfo[]>([]);
  let error = $state<string | null>(null);
  let unconfirmedOnly = $state(false);
  let confirming = $state(false);
  let pendingSport = $state<Sport | null>(null);

  const unconfirmedCount = $derived(segments.filter((s) => s.confirmed === false).length);
  const visibleSegments = $derived(unconfirmedOnly ? segments.filter((s) => s.confirmed === false) : segments);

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

  // A new segment starts with every effort shown and ticked.
  $effect(() => {
    void $selectedSegment;
    effortChoice.set(NO_CHOICE);
  });

  // Rebuild the chart context only when what charts see changes, not on a
  // rename or a new effort count.
  const info = $derived(selected ? `${selected.id}|${selected.sport}` : "");
  const ctx = $derived.by(() => {
    void $units;
    if (!info) return null;
    const [id, sport] = info.split("|");
    return makeContext({ activity: null, range: null, season: null, segment: { id: Number(id), sport: sport as Sport } });
  });

  async function rename() {
    if (!selected) return;
    const name = await askText("Segment name", selected.name);
    if (name && name !== selected.name) {
      await api.segmentsRename(selected.id, name).catch((e) => (error = errorMessage(e)));
      bumpData();
    }
  }

  async function remove() {
    if (!selected || !(await askConfirm(`Delete the segment “${selected.name}” and its efforts?`, { action: "Delete", danger: true }))) return;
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

<SplitView name="segments" width={300}>
  {#snippet side()}
    <div class="side-wrap">
      {#if unconfirmedCount > 0 || unconfirmedOnly}
        <div class="row side-bar">
          <button
            class="grow unconfirmed-filter"
            class:active={unconfirmedOnly}
            onclick={() => (unconfirmedOnly = !unconfirmedOnly)}
          >
            Needs confirmation ({unconfirmedCount})
          </button>
          <button onclick={() => runAction("segments-review")}>Review…</button>
        </div>
      {/if}
      <ul>
        {#each visibleSegments as s (s.id)}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
          <li
            class:selected={$selectedSegment === s.id}
            class:unconfirmed={s.confirmed === false}
            onclick={() => selectedSegment.set(s.id)}
          >
            <div class="row">
              <b class="grow">{s.name}</b>
              {#if s.confirmed === false}<span class="badge">suggested</span>{/if}
            </div>
            <div class="muted">
              {SPORT_LABELS[s.sport]} · {distance(s.length_m, $units, 2)} · {s.avg_grade.toFixed(1)}% · {s.effort_count} efforts{s.best_s
                ? ` · best ${duration(s.best_s)}`
                : ""}
            </div>
          </li>
        {:else}
          <li class="muted">
            {unconfirmedOnly
              ? "All segments are confirmed."
              : "No segments yet. Brush a stretch on an activity's plot and choose “Create segment”."}
          </li>
        {/each}
      </ul>
    </div>
  {/snippet}
  <section class="main">
    {#if error}<p class="error">{error}</p>{/if}
    {#if selected && ctx}
      <header class="row">
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <h2 class="grow" title="Click to rename" onclick={rename}>{selected.name}</h2>
        <span class="muted">
          {SPORT_LABELS[selected.sport]} · {distance(selected.length_m, $units, 2)} · ↑ {elevation(selected.gain_m, $units)} · {selected.avg_grade.toFixed(1)}%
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
      <p class="muted">Select a segment.</p>
    {/if}
  </section>
</SplitView>

<style>
  .side-wrap {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .side-bar {
    padding: 6px 8px;
    gap: 6px;
    border-bottom: 1px solid var(--border);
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
  .badge {
    font-size: 0.78em;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid #d97706;
    background: rgba(245, 158, 11, 0.18);
    color: #b45309;
    font-weight: 600;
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
  }
  h2 {
    margin: 0;
    font-size: calc(17px * var(--font-scale, 1));
    cursor: text;
  }
</style>
