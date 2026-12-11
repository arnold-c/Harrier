<script lang="ts">
  // The auto-import's review list: new activities wait here to be accepted,
  // viewed and edited full screen, merged, or skipped once or for good.
  // Labels such as A1, A2 and B1 set up several merges at once.
  import { errorMessage } from "../api/client";
  import type { StagedActivity } from "../api/client";
  import { escapeClose } from "../lib/escape";
  import { SPORT_COLOURS, activityTime, distance, duration } from "../lib/format";
  import { byStart, guessMode, labelAsGroup, labelProblems, mergeGroups, suggestGroups, tidyLabel } from "../lib/merge";
  import { units } from "../state/context";
  import { acceptStaged, mergeLabels, reviewOpen, showFullScreen, skipStaged, staged } from "./review";
  import type { MergeRequest } from "./review";

  let selected = $state<Record<number, boolean>>({});
  let error = $state<string | null>(null);
  let busy = $state(false);

  const ids = $derived($staged.map((s) => s.activity.id));
  const chosen = $derived(ids.filter((id) => selected[id]));
  const allChosen = $derived(ids.length > 0 && chosen.length === ids.length);
  const groups = $derived(mergeGroups($mergeLabels, ids));
  const problems = $derived(labelProblems(Object.fromEntries(ids.map((id) => [id, $mergeLabels[id] ?? ""]))));
  const duplicatePairs = $derived($staged.filter((s) => s.likely_duplicate !== null));

  // A new batch starts with everything ticked.
  $effect(() => {
    const fresh = ids.filter((id) => !(id in selected));
    if (fresh.length) selected = { ...selected, ...Object.fromEntries(fresh.map((id) => [id, true])) };
  });

  $effect(() => {
    if ($reviewOpen && ids.length === 0) reviewOpen.set(false);
  });

  async function run(f: () => Promise<void>) {
    busy = true;
    try {
      await f();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  function setLabel(id: number, text: string) {
    mergeLabels.update((l) => ({ ...l, [id]: tidyLabel(text) }));
  }

  function labelChosen() {
    const inOrder = byStart($staged.filter((s) => selected[s.activity.id]).map((s) => s.activity)).map((a) => a.id);
    mergeLabels.set(labelAsGroup($mergeLabels, inOrder));
  }

  function mergeLabelled() {
    const byId = new Map($staged.map((s) => [s.activity.id, s.activity]));
    const queue: MergeRequest[] = groups.map((g) => ({
      ids: g.ids,
      mode: guessMode(g.ids.map((id) => byId.get(id)!)),
      label: g.group,
    }));
    showFullScreen({ kind: "merge", queue, from: "review" });
  }

  function mergeWithDuplicate(s: StagedActivity) {
    if (!s.likely_duplicate) return;
    showFullScreen({
      kind: "merge",
      queue: [{ ids: [s.likely_duplicate.id, s.activity.id], mode: "combine", label: s.activity.name, deleteSources: true }],
      from: "review",
    });
  }

  function resolveAllDuplicates() {
    if (duplicatePairs.length === 0) return;
    showFullScreen({
      kind: "merge",
      queue: duplicatePairs.map((s) => ({
        ids: [s.likely_duplicate!.id, s.activity.id],
        mode: "combine",
        label: s.activity.name,
        deleteSources: true,
      })),
      from: "review",
    });
  }

  const fileName = (path: string | null) => path?.split(/[\\/]/).pop() ?? "";
  const close = () => reviewOpen.set(false);
</script>

{#if $reviewOpen && ids.length > 0}
  <div class="modal-backdrop" use:escapeClose={close}>
    <div class="modal review" role="dialog" aria-modal="true" aria-label="New activities">
      <div class="row">
        <h3 class="grow">New activities to review ({ids.length})</h3>
        <button onclick={close} title="Keep them waiting; the Review button brings this back">Later</button>
      </div>
      <p class="muted">
        Accept them into the library, view and edit them full screen first, or skip them: once (offered again next time
        Harrier sees the file) or for good. To merge, label the activities of each merge with a letter and their order,
        such as A1 and A2 (for a Combine, 1 is the base whose name and laps are kept), then choose Merge.
      </p>
      {#if error}<p class="error">{error}</p>{/if}
      <table>
        <thead>
          <tr>
            <th><input type="checkbox" checked={allChosen} onchange={() => (selected = Object.fromEntries(ids.map((id) => [id, !allChosen])))} title="Select all" /></th>
            <th title="Merge label: a group letter and position, e.g. A1">Label</th>
            <th class="name">Activity</th>
            <th>Start</th>
            <th>Time</th>
            <th>Distance</th>
            <th>Device · file</th>
          </tr>
        </thead>
        <tbody>
          {#each $staged as s (s.activity.id)}
            {@const a = s.activity}
            <tr class:chosen={selected[a.id]}>
              <td><input type="checkbox" bind:checked={selected[a.id]} /></td>
              <td>
                <input
                  class="label"
                  value={$mergeLabels[a.id] ?? ""}
                  placeholder="–"
                  onchange={(e) => setLabel(a.id, (e.target as HTMLInputElement).value)}
                  aria-label="Merge label"
                />
              </td>
              <td class="name">
                <span class="bar" style:background={SPORT_COLOURS[a.sport]}></span>
                {a.name}
                {#if s.likely_duplicate}
                  {@const d = s.likely_duplicate}
                  <div class="dup muted">
                    Looks like “{d.name}” ({activityTime(d.start_utc, d.tz_offset_s)}, {duration(d.duration_s)}) in the library
                    <button onclick={() => mergeWithDuplicate(s)} title="Add this recording's streams to it">Merge with it…</button>
                  </div>
                {/if}
              </td>
              <td>{activityTime(a.start_utc, a.tz_offset_s)}</td>
              <td>{duration(a.duration_s)}</td>
              <td>{a.distance_m ? distance(a.distance_m, $units) : ""}</td>
              <td class="muted file" title={a.source_path ?? ""}>{[a.device, fileName(a.source_path)].filter(Boolean).join(" · ")}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#each problems as p (p)}<p class="error">{p}</p>{/each}
      <div class="row actions">
        <span class="muted">{chosen.length} selected:</span>
        <button class="primary" disabled={busy || !chosen.length} onclick={() => run(() => acceptStaged(chosen))}>Accept</button>
        <button disabled={!chosen.length} onclick={() => showFullScreen({ kind: "review", ids: chosen })} title="Show them full screen, like the Activities tab, to check and edit before accepting">
          View and edit…
        </button>
        <button disabled={chosen.length < 2} onclick={labelChosen} title="Label the selected activities as the next merge group, in time order">Label as a group</button>
        <button disabled={busy || !chosen.length} onclick={() => run(() => skipStaged(chosen, false))} title="Leave them out now; offered again next time Harrier sees the files">
          Skip once
        </button>
        <button class="danger" disabled={busy || !chosen.length} onclick={() => run(() => skipStaged(chosen, true))} title="Never offer these files again (Settings lists them)">
          Skip for good
        </button>
        <span class="grow"></span>
        {#if duplicatePairs.length > 0}
          <button
            class="primary"
            onclick={resolveAllDuplicates}
            title="Walk through each duplicate pair in the merge view to resolve conflicts and discard the duplicate"
          >
            Resolve duplicates ({duplicatePairs.length})…
          </button>
        {/if}
        <button
          onclick={() => mergeLabels.set(suggestGroups($staged.map((s) => s.activity), $mergeLabels))}
          title="Label unlabelled activities of the same sport that overlap or follow within 15 minutes"
        >
          Suggest groups
        </button>
        <button disabled={groups.length === 0 || problems.length > 0} onclick={mergeLabelled} title="Set up and preview each labelled group's merge in turn">
          Merge {groups.length ? groups.map((g) => g.group).join(", ") : "labelled"}…
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .review {
    width: min(1100px, 92vw);
    max-width: 92vw;
  }
  h3 {
    margin: 0;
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
    padding: 4px 6px;
  }
  td {
    padding: 4px 6px;
    border-bottom: 1px solid var(--border);
    vertical-align: top;
    white-space: nowrap;
  }
  td.name {
    white-space: normal;
  }
  tr.chosen {
    background: var(--selection);
  }
  .label {
    width: 3.5em;
    text-transform: uppercase;
  }
  .bar {
    display: inline-block;
    width: 4px;
    height: 1em;
    border-radius: 2px;
    vertical-align: middle;
    margin-right: 4px;
  }
  .dup {
    margin-top: 2px;
  }
  .file {
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .actions {
    margin-top: 12px;
    flex-wrap: wrap;
  }
</style>
