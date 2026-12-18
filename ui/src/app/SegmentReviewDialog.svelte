<script lang="ts">
  // Popup for reviewing imported segments whose sport was inferred and not yet
  // confirmed. Lets the user adjust the sport, confirm individually or all at
  // once, jump to a segment, or delete unwanted suggestions.
  import { api, errorMessage } from "../api/client";
  import type { SegmentInfo, Sport } from "../api/client";
  import { askConfirm } from "../lib/ask";
  import { escapeClose } from "../lib/escape";
  import { SPORT_LABELS, distance, duration } from "../lib/format";
  import { bumpData, selectedSegment, sportUnits, tab } from "../state/context";

  let {
    segments,
    onclose,
  }: {
    segments: SegmentInfo[];
    onclose: () => void;
  } = $props();

  let chosenSport = $state<Record<number, Sport>>({});
  let busyId = $state<number | null>(null);
  let busyAll = $state(false);
  let error = $state<string | null>(null);

  const unconfirmed = $derived(segments.filter((s) => s.confirmed === false));

  function sportFor(s: SegmentInfo): Sport {
    return chosenSport[s.id] ?? s.sport;
  }

  async function confirmOne(s: SegmentInfo) {
    busyId = s.id;
    try {
      await api.segmentsConfirm(s.id, sportFor(s));
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyId = null;
    }
  }

  async function confirmAll() {
    busyAll = true;
    try {
      for (const s of unconfirmed) {
        await api.segmentsConfirm(s.id, sportFor(s));
      }
      error = null;
      bumpData();
      onclose();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyAll = false;
    }
  }

  async function removeOne(s: SegmentInfo) {
    if (!(await askConfirm(`Delete the suggested segment “${s.name}” and its efforts?`, { action: "Delete", danger: true }))) return;
    busyId = s.id;
    try {
      await api.segmentsDelete(s.id);
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyId = null;
    }
  }

  function openSegment(id: number) {
    selectedSegment.set(id);
    tab.set("segments");
    onclose();
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal seg-review" role="dialog" aria-modal="true" aria-label="Review unconfirmed segments">
    <div class="row">
      <h3 class="grow">Segments needing confirmation ({unconfirmed.length})</h3>
      <button onclick={onclose}>Close</button>
    </div>
    <p class="muted">
      These segments were imported without a locked-in sport. Check the suggested sport (changing it re-matches efforts
      against activities of that sport), then confirm or delete each one.
    </p>
    {#if error}<p class="error">{error}</p>{/if}
    {#if unconfirmed.length === 0}
      <p class="muted">All segments are confirmed.</p>
    {:else}
      <div class="table-wrap">
        <table>
          <thead>
            <tr>
              <th>Segment</th>
              <th>Suggested sport</th>
              <th class="num">Length</th>
              <th class="num">Efforts</th>
              <th class="num">Best</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {#each unconfirmed as s (s.id)}
              <tr>
                <td>
                  <a href="#top" onclick={(e) => { e.preventDefault(); openSegment(s.id); }}>{s.name}</a>
                </td>
                <td>
                  <select
                    value={sportFor(s)}
                    disabled={busyId === s.id || busyAll}
                    onchange={(e) => (chosenSport = { ...chosenSport, [s.id]: (e.target as HTMLSelectElement).value as Sport })}
                  >
                    {#each Object.entries(SPORT_LABELS) as [key, label] (key)}
                      <option value={key}>{label}</option>
                    {/each}
                  </select>
                </td>
                <td class="num">{distance(s.length_m, $sportUnits(sportFor(s), s.sub_sport), 2)}</td>
                <td class="num">{s.effort_count}</td>
                <td class="num">{s.best_s ? duration(s.best_s) : "–"}</td>
                <td class="actions-cell">
                  <button class="primary" disabled={busyId === s.id || busyAll} onclick={() => confirmOne(s)}>Confirm</button>
                  <button class="danger" disabled={busyId === s.id || busyAll} onclick={() => removeOne(s)}>Delete</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="row footer">
        <span class="grow"></span>
        <button class="primary" disabled={busyAll || busyId !== null} onclick={confirmAll}>Confirm all ({unconfirmed.length})</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .seg-review {
    width: min(860px, 92vw);
    max-width: 92vw;
  }
  h3 {
    margin: 0;
  }
  .table-wrap {
    max-height: 55vh;
    overflow: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    font-weight: 600;
    color: var(--muted);
    border-bottom: 1px solid var(--border);
    padding: 5px 8px;
  }
  td {
    padding: 5px 8px;
    border-bottom: 1px solid var(--border);
    vertical-align: middle;
  }
  .actions-cell {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
    white-space: nowrap;
  }
  .footer {
    margin-top: 12px;
  }
</style>
