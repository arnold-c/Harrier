<script lang="ts">
  // Sets up one merge, previews it with every activity page (map
  // included), and commits or cancels it. Combine puts recordings of one
  // session side by side; Join puts them one after another.
  import { onDestroy, onMount, untrack } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { MergeMode, MergePlan, MergeSetup, StreamChannel } from "../../api/client";
  import { loadStaged, staged } from "../../app/review";
  import type { MergeRequest } from "../../app/review";
  import { notify } from "../../lib/ask";
  import { SPORT_COLOURS, activityTime, duration, signedDuration } from "../../lib/format";
  import { alignmentText, joinGaps, lapKey, lapOptions, moved, relativeOffsets, setJoinGap, setRelativeOffset } from "../../lib/merge";
  import SplitView from "../../layout/SplitView.svelte";
  import { bumpData, selectedActivity } from "../../state/context";
  import ActivityPane from "../activities/ActivityPane.svelte";
  import AlignChart from "./AlignChart.svelte";

  let {
    request,
    position,
    total,
    ondone,
  }: { request: MergeRequest; position: number; total: number; ondone: () => void } = $props();

  /** Channels the alignment chart can show, most telling first. */
  const CHART_CHANNELS: StreamChannel[] = ["power", "hr", "cadence", "speed", "alt"];
  const NUDGES = [-60, -10, -1, 1, 10, 60];

  let mode = $state<MergeMode>(untrack(() => request.mode));
  let order = $state<number[]>(untrack(() => [...request.ids]));
  let setup = $state<MergeSetup | null>(null);
  let plan = $state<MergePlan | null>(null);
  /** The part whose alignment is charted. */
  let focus = $state(1);
  let preview = $state<number | null>(null);
  /** The plan the preview was built from. */
  let built = $state<string | null>(null);
  let deleteSources = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let finished = false;

  const stale = $derived(preview !== null && plan !== null && built !== JSON.stringify(plan));
  const inLibrary = $derived(order.filter((id) => !$staged.some((s) => s.activity.id === id)));
  const offsets = $derived(plan ? relativeOffsets(plan) : []);
  const gaps = $derived(plan && setup ? joinGaps(plan, setup.lengths) : []);
  const names = $derived(new Map(setup?.activities.map((a, i) => [a.id, `${i + 1}. ${a.name}`]) ?? []));
  const laps = $derived(setup ? lapOptions(mode, setup.activities, setup.laps) : []);
  const chartChannel = $derived(
    CHART_CHANNELS.find((c) => setup?.streams.some((s) => s.key === c && s.parts.includes(order[0]) && s.parts.includes(order[focus]))) ?? null,
  );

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

  /** Asks for a fresh plan for the current mode and order, keeping stream choices that still apply. */
  function suggest() {
    return run(async () => {
      const next = await api.mergeSuggest(mode, order);
      if (plan?.mode === mode) {
        for (const [key, id] of Object.entries(plan.sources)) {
          if (next.streams.some((s) => s.key === key && s.parts.includes(id))) next.plan.sources[key] = id;
        }
        const kept = lapKey(plan.laps);
        if (lapOptions(mode, next.activities, next.laps).some((o) => o.key === kept)) next.plan.laps = plan.laps;
      }
      setup = next;
      plan = next.plan;
      focus = Math.min(Math.max(focus, 1), order.length - 1);
    });
  }

  onMount(() => {
    if (!inTauri()) return;
    api.settingsGet("merge_delete_sources").then((v) => (deleteSources = v === true));
    suggest();
  });

  onDestroy(() => {
    if (preview !== null && !finished) api.mergeDiscard(preview).catch(() => {});
  });

  function setMode(m: MergeMode) {
    mode = m;
    suggest();
  }

  function reorder(i: number, by: number) {
    order = moved(order, i, by);
    suggest();
  }

  function setOffset(i: number, seconds: number) {
    if (!plan || !setup || !Number.isFinite(seconds)) return;
    plan = mode === "combine" ? setRelativeOffset(plan, i, seconds) : setJoinGap(plan, setup.lengths, i, seconds);
  }

  function setLaps(key: string) {
    const option = laps.find((o) => o.key === key);
    if (plan && option) plan = { ...plan, laps: option.source };
  }

  function setSource(key: string, id: number) {
    if (plan) plan = { ...plan, sources: { ...plan.sources, [key]: id } };
  }

  async function buildPreview() {
    if (!plan) return;
    const snapshot = $state.snapshot(plan);
    preview = await api.mergePreview(snapshot, preview);
    built = JSON.stringify(snapshot);
    bumpData();
  }

  const commit = () =>
    run(async () => {
      if (preview === null || stale) await buildPreview();
      if (preview === null) return;
      await api.mergeCommit(preview, order, deleteSources);
      finished = true;
      notify(mergedMessage(deleteSources ? [] : inLibrary));
      // The Activities tab shows the merged activity next.
      selectedActivity.set(preview);
      await loadStaged();
      bumpData();
      ondone();
    });

  /** What the user should know after merging, keeping `kept` as copies. */
  function mergedMessage(kept: number[]): string {
    if (kept.length === 0) return "Merged.";
    const one = kept.length === 1;
    const tests = kept.some((id) => (setup?.test_intervals[order.indexOf(id)] ?? 0) > 0);
    return (
      `Merged. The ${kept.length} original ${one ? "activity is" : "activities are"} kept as ${one ? "a copy" : "copies"}, ` +
      `so ${one ? "its" : "their"} training load${tests ? " and test efforts for CP fits" : ""} count twice ` +
      `until you delete ${one ? "it" : "them"} from the Activities tab.`
    );
  }

  const cancel = () =>
    run(async () => {
      if (preview !== null) await api.mergeDiscard(preview);
      preview = null;
      finished = true;
      ondone();
    });
</script>

<div class="screen">
  <header class="row">
    <strong>Merge{request.label ? ` ${request.label}` : ""}</strong>
    {#if total > 1}<span class="muted">{position} of {total}</span>{/if}
    <label><input type="radio" name="mode" checked={mode === "combine"} onchange={() => setMode("combine")} /> Combine streams</label>
    <label><input type="radio" name="mode" checked={mode === "join"} onchange={() => setMode("join")} /> Join one after another</label>
    <span class="grow"></span>
    {#if error}<span class="error">{error}</span>{/if}
    <button disabled={busy} onclick={cancel}>{position < total ? "Skip this merge" : "Cancel"}</button>
    <button disabled={busy || !plan} onclick={() => run(buildPreview)}>{preview === null ? "Preview" : "Update preview"}</button>
    <button class="primary" disabled={busy || !plan} onclick={commit}>Merge</button>
  </header>
  <div class="body">
    <SplitView name="merge" width={440} max={760}>
      {#snippet side()}
        <div class="setup">
          <p class="muted">
            {#if mode === "combine"}
              Puts recordings of the same session side by side: one activity with every stream. Parts are matched on a
              stream they share where possible, else by start time. The first part is the base: its name, sport and laps
              are kept, and its streams win unless you choose otherwise below.
            {:else}
              Puts recordings of one session one after another, in this order: one longer activity. Parts that follow one
              another in time keep the gap between them.
            {/if}
          </p>
          {#if setup && plan}
            {#each setup.activities as a, i (a.id)}
              {@const value = mode === "combine" ? offsets[i] : gaps[i]}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="part" class:focus={mode === "combine" && i === focus} onclick={() => i > 0 && (focus = i)}>
                <div class="row">
                  <span class="bar" style:background={SPORT_COLOURS[a.sport]}></span>
                  <strong class="grow">{i + 1}. {a.name}</strong>
                  {#if mode === "combine" && i === 0}<span class="chip" style:background="var(--accent)">base</span>{/if}
                  <button disabled={busy || i === 0} onclick={(e) => {
                      e.stopPropagation();
                      reorder(i, -1);
                    }} title={mode === "combine" ? "Move up; the first is the base" : "Move earlier"}>▲</button>
                  <button disabled={busy || i === order.length - 1} onclick={(e) => {
                      e.stopPropagation();
                      reorder(i, 1);
                    }} title="Move down">▼</button>
                </div>
                <div class="muted">
                  {activityTime(a.start_utc, a.tz_offset_s)} · {duration(setup.lengths[i])}{a.device ? ` · ${a.device}` : ""} ·
                  {inLibrary.includes(a.id) ? "in the library" : "new"}
                </div>
                {#if i > 0}
                  <div class="row">
                    <span>{mode === "combine" ? "Starts" : "Gap before"}</span>
                    <input class="seconds" type="number" step="1" value={value} onchange={(e) => setOffset(i, Number((e.target as HTMLInputElement).value))} />
                    <span class="muted">s {mode === "combine" ? `(${signedDuration(value)} from the base)` : `(${duration(value)})`}</span>
                  </div>
                  <div class="row nudges">
                    {#each NUDGES as d (d)}
                      <button
                        onclick={(e) => {
                          e.stopPropagation();
                          setOffset(i, value + d);
                        }}>{d > 0 ? `+${d}` : d}</button>
                    {/each}
                  </div>
                  <div class="muted">Placed {alignmentText(plan.parts[i].alignment)}</div>
                {/if}
              </div>
            {/each}
            <div class="row">
              <button disabled={busy} onclick={suggest} title="Match the parts again, as at the start">Match again automatically</button>
            </div>
            {#if laps.length}
              <h4>Laps</h4>
              <select value={lapKey(plan.laps)} onchange={(e) => setLaps((e.target as HTMLSelectElement).value)}>
                {#each laps as o (o.key)}<option value={o.key}>{o.label}</option>{/each}
              </select>
              <p class="muted">
                {#if plan.laps.kind === "regular"}
                  Rebuilt over the whole merged activity, so there is no short lap where the recordings meet.
                {:else if plan.laps.kind === "part"}
                  Where another recording runs on well before or after this one, that recording's laps are used there,
                  with a lap ending at the junction.
                {:else}
                  Each part keeps its laps; a part without laps is one lap.
                {/if}
              </p>
            {/if}
            {#if mode === "combine" && chartChannel}
              <AlignChart base={order[0]} part={order[focus]} channel={chartChannel} offset={offsets[focus]} />
            {/if}
            {#if mode === "combine"}
              <h4>Streams</h4>
              <table>
                <tbody>
                  {#each setup.streams as s (s.key)}
                    {@const key = String(s.key)}
                    <tr>
                      <td>{key}{s.unit ? ` (${s.unit})` : ""}</td>
                      <td>
                        {#if s.parts.length > 1}
                          <select value={plan.sources[key] ?? s.parts[0]} onchange={(e) => setSource(key, Number((e.target as HTMLSelectElement).value))}>
                            {#each s.parts as id (id)}<option value={id}>from {names.get(id)}</option>{/each}
                          </select>
                        {:else}
                          <span class="muted">from {names.get(s.parts[0])}</span>
                        {/if}
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
          {/if}
          {#if inLibrary.length}
            <label class="check">
              <input type="checkbox" bind:checked={deleteSources} />
              Delete the {inLibrary.length} library {inLibrary.length === 1 ? "activity" : "activities"} after merging
            </label>
            <p class="muted">Otherwise they are kept as copies for you to delete. New activities from the review are always replaced by the merge.</p>
          {/if}
        </div>
      {/snippet}
      {#if preview !== null}
        {#if stale}
          <p class="stale row">
            <span class="grow">The setup has changed since this preview.</span>
            <button disabled={busy} onclick={() => run(buildPreview)}>Update preview</button>
          </p>
        {/if}
        <ActivityPane id={preview} deletable={false}>
          {#snippet actions()}<span class="chip" style:background="var(--accent)">preview</span>{/snippet}
        </ActivityPane>
      {:else}
        <div class="empty">
          <p class="muted">Set up the merge on the left, then preview it to check every page, the map included, before merging.</p>
          <button class="primary" disabled={busy || !plan} onclick={() => run(buildPreview)}>Preview</button>
        </div>
      {/if}
    </SplitView>
  </div>
</div>

<style>
  .screen {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  header {
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
    flex-wrap: wrap;
  }
  .body {
    flex: 1;
    min-height: 0;
  }
  .setup {
    height: 100%;
    overflow: auto;
    padding: 8px;
    display: grid;
    gap: 8px;
    align-content: start;
  }
  .setup p {
    margin: 0;
  }
  .part {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 8px;
    display: grid;
    gap: 4px;
  }
  .part.focus {
    border-color: var(--accent);
  }
  .bar {
    width: 4px;
    align-self: stretch;
    border-radius: 2px;
  }
  .seconds {
    width: 7em;
  }
  .nudges button {
    padding: 0 6px;
  }
  h4 {
    margin: 4px 0 0;
  }
  td {
    padding: 2px 4px;
  }
  .check {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .stale {
    margin: 0;
    padding: 4px 8px;
    border-radius: 6px;
    background: var(--selection);
  }
  .empty {
    display: grid;
    gap: 8px;
    justify-items: start;
    padding: 16px;
  }
</style>
