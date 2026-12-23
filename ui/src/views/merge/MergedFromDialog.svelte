<script lang="ts">
  // The activities a merged activity was built from, kept hidden while the
  // merge stands: each can be shown on its own, and undoing the merge puts
  // them back where they were (the library or the review list) and deletes
  // the merged activity.
  import { api, errorMessage } from "../../api/client";
  import type { Activity, MatchVerdict } from "../../api/client";
  import { loadStaged } from "../../app/review";
  import { askConfirm, notify } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { activityTime, duration } from "../../lib/format";
  import { describeVerdict } from "../../lib/matching";
  import { activitySportColour, activitySportLabel } from "../../lib/sports.svelte";
  import { bumpData, selectedActivity } from "../../state/context";

  let {
    merged,
    parts,
    verdict = null,
    onclose,
  }: {
    merged: Activity;
    parts: Activity[];
    /** Set for a merge made on import, stacking a recording of the same session. */
    verdict?: MatchVerdict | null;
    onclose: () => void;
  } = $props();

  let busy = $state(false);
  let error = $state<string | null>(null);

  function show(id: number) {
    selectedActivity.set(id);
    onclose();
  }

  async function undo() {
    const question = `Undo the merge? “${merged.name}” is deleted and the ${parts.length} activities it was merged from come back.`;
    if (!(await askConfirm(question, { action: "Undo merge", danger: true }))) return;
    busy = true;
    try {
      const restored = await api.mergeUndo(merged.id);
      await loadStaged();
      notify(`Merge undone: ${restored.length} activities are back, in the library or the review list.`);
      selectedActivity.set(restored[0] ?? null);
      bumpData();
      onclose();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal" role="dialog" aria-modal="true" aria-label="Merged from">
    <h3>Merged from {parts.length} activities</h3>
    {#if verdict}
      <p>Stacked automatically on import, as close recordings of one session: {describeVerdict(verdict)}.</p>
    {/if}
    <p class="muted">Kept hidden so the merge can be undone. They stay out of the lists, training load and CP fits.</p>
    {#if error}<p class="error">{error}</p>{/if}
    <ol class="parts">
      {#each parts as p (p.id)}
        <li class="row">
          <span class="bar" style:background={activitySportColour(p)}></span>
          <span class="grow">
            <strong>{p.name}</strong>
            <span class="muted">
              {activitySportLabel(p)} · {activityTime(p.start_utc, p.tz_offset_s)} · {duration(p.duration_s)} ·
              {p.format.toUpperCase()}{p.device ? ` · ${p.device}` : ""}
            </span>
          </span>
          <button onclick={() => show(p.id)} title="Show this activity as it was before the merge">Show</button>
        </li>
      {/each}
    </ol>
    <div class="row actions">
      <span class="grow"></span>
      <button onclick={onclose}>Close</button>
      <button class="danger" disabled={busy} onclick={undo}>Undo merge…</button>
    </div>
  </div>
</div>

<style>
  .parts {
    list-style: none;
    padding: 0;
    margin: 8px 0;
    display: grid;
    gap: 6px;
  }
  .parts li {
    gap: 8px;
    align-items: center;
  }
  .parts .grow {
    display: grid;
  }
  .bar {
    width: 4px;
    align-self: stretch;
    border-radius: 2px;
  }
  .actions {
    gap: 6px;
  }
</style>
