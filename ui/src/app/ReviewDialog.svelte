<script lang="ts">
  // The auto-import's review list: new activities wait here to be accepted,
  // viewed and edited full screen, merged, or skipped once or for good.
  // Labels such as A1, A2 and B1 set up several merges at once.
  import { api, errorMessage, inTauri } from "../api/client";
  import type { StagedActivity } from "../api/client";
  import { escapeClose } from "../lib/escape";
  import { activityTime, distance, duration } from "../lib/format";
  import { activitySportColour } from "../lib/sports.svelte";
  import { MERGE_KIND_LABELS, NO_FILTERS, describeMatch, mergeKind, passes, within } from "../lib/matching";
  import type { ReviewFilters } from "../lib/matching";
  import { byStart, guessMode, labelAsGroup, labelProblems, mergeGroups, suggestGroups, tidyLabel } from "../lib/merge";
  import { tickedRange } from "../lib/selection";
  import { sportUnits } from "../state/context";
  import {
    MERGE_CTA_LABEL,
    acceptStaged,
    mergeLabels,
    openDuplicateMerge,
    reviewOpen,
    showFullScreen,
    skipStaged,
    staged,
  } from "./review";
  import type { MergeRequest } from "./review";

  type Option = { key: string; label: string; title: string };
  /** The filter groups, each narrowing the others (see `passes`). */
  const SHOW: Option[] = [
    { key: "all", label: "All", title: "Every new activity" },
    { key: "compare", label: "To compare", title: "Only activities that match one in the library and need comparing before merging" },
    { key: "new", label: "No match", title: "Only activities with no match in the library, ready to accept" },
    {
      key: "duplicates",
      label: "Library duplicates",
      title: "Only library activities a duplicate scan moved here: accept to put one back, merge, or skip to delete it",
    },
  ];
  const KINDS: Option[] = [
    { key: "all", label: "All", title: "Any merge" },
    { key: "stack", label: "Stack", title: "Recordings of the same session as a library activity, to stack onto it" },
    { key: "extend", label: "Extend", title: "Activities that continue a library activity, to extend it" },
  ];
  const CLOSENESS: Option[] = [
    { key: "off", label: "Off", title: "However close the matches are" },
    {
      key: "within",
      label: "Within",
      title: "Recordings of the same session whose shared streams all differ by at most this much, with no details in conflict and no extra time",
    },
    { key: "outside", label: "Not within", title: "Matches that are not within this much: they need a closer look" },
  ];

  let filters = $state<ReviewFilters>({ ...NO_FILTERS });
  let selected = $state<Record<number, boolean>>({});
  /** The box last clicked, where a shift-click range starts. */
  let anchor: number | null = null;
  let error = $state<string | null>(null);
  let busy = $state(false);

  const ids = $derived($staged.map((s) => s.activity.id));
  const isClose = (s: StagedActivity) => within(s.matched, filters.tolerancePct, filters.timeToleranceS);
  const shown = $derived($staged.filter((s) => passes(s, filters)));
  const shownIds = $derived(shown.map((s) => s.activity.id));
  /** How many one option of a group shows on its own, at the chosen tolerance. */
  const count = (option: Partial<ReviewFilters>) => {
    const f = { ...NO_FILTERS, tolerancePct: filters.tolerancePct, timeToleranceS: filters.timeToleranceS, ...option };
    return $staged.filter((s) => passes(s, f)).length;
  };
  /** Ticked rows that are shown; actions apply only to these. */
  const chosen = $derived(shownIds.filter((id) => selected[id]));
  const allChosen = $derived(shownIds.length > 0 && chosen.length === shownIds.length);
  const noneChosen = $derived(chosen.length === 0);
  const groups = $derived(mergeGroups($mergeLabels, ids));
  const problems = $derived(labelProblems(Object.fromEntries(ids.map((id) => [id, $mergeLabels[id] ?? ""]))));
  const duplicatePairs = $derived($staged.filter((s) => s.likely_duplicate !== null));

  function selectAll(checked: boolean) {
    selected = { ...selected, ...Object.fromEntries(shownIds.map((id) => [id, checked])) };
  }

  /** Ticks or unticks a box, or with shift every box from the last one clicked. */
  function tick(id: number, e: MouseEvent) {
    const checked = (e.currentTarget as HTMLInputElement).checked;
    const range = tickedRange(shownIds, anchor, id, e.shiftKey);
    selected = { ...selected, ...Object.fromEntries(range.map((k) => [k, checked])) };
    anchor = id;
  }

  // The tolerances start at the import settings' each time the list opens.
  $effect(() => {
    if (!$reviewOpen || !inTauri()) return;
    api
      .matchOptionsGet()
      .then((o) => {
        filters.tolerancePct = o.stream_tolerance_pct ?? filters.tolerancePct;
        filters.timeToleranceS = o.time_tolerance_s ?? filters.timeToleranceS;
      })
      .catch(() => {});
  });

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
    const inOrder = byStart(shown.filter((s) => chosen.includes(s.activity.id)).map((s) => s.activity)).map((a) => a.id);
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
    openDuplicateMerge(s, "review");
  }

  function resolveAllDuplicates() {
    // Worked out in turn: an earlier merge may replace the library activity a later one matches.
    const queue = duplicatePairs.map((s) => ({ staged: s.activity.id }));
    if (queue.length) showFullScreen({ kind: "merge", queue, from: "review" });
  }

  const fileName = (path: string | null) => path?.split(/[\\/]/).pop() ?? "";
  const close = () => reviewOpen.set(false);
</script>

{#if $reviewOpen && ids.length > 0}
  <div class="modal-backdrop review-backdrop" use:escapeClose={close}>
    <div class="modal review" role="dialog" aria-modal="true" aria-label="New activities">
      <div class="review-header">
        <div class="row header-top">
          <h3 class="grow">Activities to review ({ids.length})</h3>
          <button type="button" class="mini" disabled={allChosen} onclick={() => selectAll(true)}>Select all</button>
          <button type="button" class="mini" disabled={noneChosen} onclick={() => selectAll(false)}>Select none</button>
          <button type="button" onclick={close} title="Keep them waiting; the Review button brings this back">Later</button>
        </div>
        <p class="muted intro">
          For activities matched to an existing recording, choose <strong>{MERGE_CTA_LABEL}</strong> to compare existing and imported fields side by side before merging:
          <strong>Stack</strong> a recording of the same session, or <strong>Extend</strong> with one that continues it.
          For standalone new recordings, choose <strong>Accept</strong>, <strong>View and edit…</strong>, or <strong>Skip</strong>.
        </p>
        {#snippet group(label: string, options: Option[], value: string, set: (key: string) => void, filter: (key: string) => Partial<ReviewFilters>)}
          <div class="row group" role="group" aria-label={label}>
            <span class="muted">{label}:</span>
            {#each options as o (o.key)}
              <button type="button" class="mini" class:on={value === o.key} aria-pressed={value === o.key} title={o.title} onclick={() => set(o.key)}>
                {o.label}{#if o.key !== "all" && o.key !== "off"}&nbsp;({count(filter(o.key))}){/if}
              </button>
            {/each}
          </div>
        {/snippet}
        <div class="row filters">
          {@render group("Show", SHOW, filters.show, (k) => (filters.show = k as ReviewFilters["show"]), (k) => ({ show: k as ReviewFilters["show"] }))}
          {@render group("Merge", KINDS, filters.kind, (k) => (filters.kind = k as ReviewFilters["kind"]), (k) => ({ kind: k as ReviewFilters["kind"] }))}
          {@render group(
            "Closeness",
            CLOSENESS,
            filters.closeness,
            (k) => (filters.closeness = k as ReviewFilters["closeness"]),
            (k) => ({ closeness: k as ReviewFilters["closeness"] }),
          )}
          <label class="tolerance" title="The most each shared stream may differ, in percent of its spread, for Within and Not within">
            <input
              class="pct"
              type="number"
              min="0"
              step="0.1"
              value={filters.tolerancePct}
              onchange={(e) => {
                const v = Number((e.target as HTMLInputElement).value);
                if (Number.isFinite(v) && v >= 0) filters.tolerancePct = v;
              }}
            />
            %
          </label>
        </div>
        {#if error}<p class="error">{error}</p>{/if}
      </div>
      <div class="review-body">
        <table>
          <thead>
            <tr>
              <th><input type="checkbox" checked={allChosen} onchange={() => selectAll(!allChosen)} title="Select all" /></th>
              <th title="Merge label: a group letter and position, e.g. A1">Label</th>
              <th class="name">Activity</th>
              <th>Start</th>
              <th>Time</th>
              <th>Distance</th>
              <th>Device · file</th>
            </tr>
          </thead>
          <tbody>
            {#each shown as s (s.activity.id)}
              {@const a = s.activity}
              <tr class:chosen={selected[a.id]}>
                <td>
                  <!-- Shift-mousedown would otherwise select the text between rows. -->
                  <input
                    type="checkbox"
                    checked={selected[a.id]}
                    onmousedown={(e) => e.shiftKey && e.preventDefault()}
                    onclick={(e) => tick(a.id, e)}
                    title="Shift-click to tick or untick every activity from the last one clicked"
                  />
                </td>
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
                  <span class="bar" style:background={activitySportColour(a)}></span>
                  {a.name}
                  {#if s.from_library}
                    <span class="chip dup-tag" title="From the library: a duplicate scan moved it here. Accept puts it back; skipping deletes it (Settings → Import lists it)">
                      Library duplicate
                    </span>
                  {/if}
                  {#if s.likely_duplicate}
                    {@const d = s.likely_duplicate}
                    <div class="dup">
                      <span class="muted">
                        {#if s.matched}<span class="chip kind">{MERGE_KIND_LABELS[mergeKind(s.matched)]}</span>{/if}
                        Matches “{d.name}” ({activityTime(d.start_utc, d.tz_offset_s)}, {duration(d.duration_s)}) in library
                        {#if s.matched}<br /><span class:close-match={isClose(s)}>{describeMatch(s.matched)}</span>{/if}
                      </span>
                      <button
                        type="button"
                        class="merge-cta"
                        onclick={() => mergeWithDuplicate(s)}
                        title={`Compare existing and imported fields side by side, choose what to keep, and merge (opens as ${s.matched?.kind === "continues" ? "Extend" : "Stack"})`}
                      >{MERGE_CTA_LABEL}</button>
                    </div>
                  {/if}
                </td>
                <td>{activityTime(a.start_utc, a.tz_offset_s)}</td>
                <td>{duration(a.duration_s)}</td>
                <td>{a.distance_m ? distance(a.distance_m, $sportUnits(a.sport, a.sub_sport)) : ""}</td>
                <td class="muted file" title={a.source_path ?? ""}>{[a.device, fileName(a.source_path)].filter(Boolean).join(" · ")}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if shown.length === 0}
          <p class="muted empty">None here. Choose another filter above.</p>
        {/if}
      </div>
      <div class="review-footer">
        {#each problems as p (p)}<p class="error problem">{p}</p>{/each}
        <div class="row actions">
          <span class="muted">{chosen.length} selected:</span>
          <button class="primary" disabled={busy || !chosen.length} onclick={() => run(() => acceptStaged(chosen))}>Accept</button>
          <button
            disabled={!chosen.length}
            onclick={() => showFullScreen({ kind: "review", ids: chosen })}
            title="Inspect standalone new recordings full screen (use Compare & merge… to compare against an existing activity)"
          >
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
              type="button"
              class="merge-cta"
              onclick={resolveAllDuplicates}
              title="Walk through each matched duplicate in the side-by-side merge view to pick fields and discard the duplicate"
            >
              Compare &amp; merge all ({duplicatePairs.length})…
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
  </div>
{/if}

<style>
  /* The same gap above and below the dialog when the list fills it. */
  .review-backdrop {
    --review-gap: 8vh;
    padding-top: var(--review-gap);
  }
  .review {
    box-sizing: border-box;
    width: min(1100px, 92vw);
    max-width: 92vw;
    max-height: calc(100vh - 2 * var(--review-gap));
    padding: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .review-header {
    flex: none;
    padding: 14px 16px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }
  .header-top {
    align-items: center;
    gap: 6px;
  }
  .intro {
    margin: 6px 0 0;
  }
  .filters {
    margin-top: 8px;
    flex-wrap: wrap;
    gap: 4px 14px;
    align-items: center;
  }
  .filters .on {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
  .group {
    gap: 4px;
  }
  .tolerance {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-left: -8px;
  }
  .pct {
    width: 4.5em;
  }
  .dup-tag {
    margin-left: 4px;
    background: #7c3aed;
    color: #fff;
  }
  .kind {
    margin-right: 4px;
    background: var(--accent);
    color: var(--accent-fg);
  }
  .close-match {
    color: var(--ok);
  }
  .empty {
    padding: 12px 0;
  }
  .review-body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 16px;
  }
  .review-footer {
    flex: none;
    padding: 10px 16px 14px;
    border-top: 1px solid var(--border);
    background: var(--panel);
  }
  .problem {
    margin: 0 0 6px;
  }
  h3 {
    margin: 0;
  }
  .mini {
    padding: 2px 8px;
    font-size: calc(11.5px * var(--font-scale, 1));
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--panel);
    text-align: left;
    font-weight: 600;
    color: var(--muted);
    border-bottom: 1px solid var(--border);
    padding: 6px;
  }
  td {
    padding: 5px 6px;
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
    margin-top: 4px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
  }
  .merge-cta {
    background: #ea580c;
    border-color: #c2410c;
    color: #fff;
    font-weight: 600;
    padding: 3px 10px;
    line-height: 1.25;
    white-space: normal;
    text-align: center;
    flex-shrink: 0;
  }
  .merge-cta:hover {
    background: #c2410c;
    border-color: #9a3412;
    color: #fff;
  }
  .file {
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .actions {
    flex-wrap: wrap;
    gap: 6px;
  }
</style>
