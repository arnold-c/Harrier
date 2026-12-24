<script lang="ts">
  // Sets up one merge, previews it with every activity page (map
  // included), and commits or cancels it. Combine ("Stack") puts
  // recordings of one session side by side; Join ("Extend") puts them one
  // after another.
  import { onDestroy, onMount, untrack } from "svelte";
  import { api, errorMessage, inTauri, resolve } from "../../api/client";
  import type { Bounds, DataRequest, MergeField, MergeFieldChoice, MergeMode, MergePlan, MergeSetup, MergeSources, StreamChannel } from "../../api/client";
  import { keepSeparate, loadStaged, mergeExtent, mergeFieldHighlights, staged } from "../../app/review";
  import type { MergeFieldHighlight, MergeRequest } from "../../app/review";
  import { bindings, onActions, shortcutHint } from "../../app/actions";
  import { notify } from "../../lib/ask";
  import { activityTime, duration, signedDuration } from "../../lib/format";
  import { activitySportColour } from "../../lib/sports.svelte";
  import {
    alignmentText,
    fieldDiffKind,
    joinGaps,
    lapKey,
    lapOptions,
    MERGE_SOURCES_LABELS,
    MERGE_SOURCES_SETTING,
    mergedSpan,
    mergeSourcesFor,
    MODE_LABELS,
    moved,
    parseMergeSources,
    nextFieldChoice,
    partStretch,
    relativeOffsets,
    setJoinGap,
    setRelativeOffset,
    streamSourcesText,
    streamsFrom,
    allStreamsFrom,
    unionBounds,
  } from "../../lib/merge";
  import SplitView from "../../layout/SplitView.svelte";
  import { bumpData, selectedActivity } from "../../state/context";
  import ActivityPane from "../activities/ActivityPane.svelte";
  import AlignChart from "./AlignChart.svelte";

  let {
    request,
    position,
    total,
    ondone,
    onexit,
  }: {
    request: MergeRequest;
    position: number;
    total: number;
    /** After this merge is committed, skipped or kept separate, with the activities a commit removed. */
    ondone: (removed?: number[]) => void;
    /** Leaves the whole queue, skipping this merge and those after it. */
    onexit: () => void;
  } = $props();

  const MODES: MergeMode[] = ["combine", "join"];
  const MERGE_SOURCES: MergeSources[] = ["hide", "keep", "delete"];
  /** Channels the alignment chart can show, most telling first. */
  const CHART_CHANNELS: StreamChannel[] = ["power", "hr", "cadence", "speed", "alt"];
  const NUDGES = [-60, -10, -1, 1, 10, 60];
  /** How long the setup must rest before the preview is built again, so nudges in a row build once. */
  const AUTO_PREVIEW_MS = 400;

  const FIELD_LABELS: Record<MergeField, string> = {
    name: "Title",
    sport: "Sport",
    rpe: "RPE",
    weight: "Weight",
    workout_zone: "Workout zone",
    workout_code: "Workout code",
    keywords: "Keywords",
    notes: "Notes",
    is_test: "Test effort",
  };

  let mode = $state<MergeMode>(untrack(() => request.mode));
  let order = $state<number[]>(untrack(() => [...request.ids]));
  let setup = $state<MergeSetup | null>(null);
  let plan = $state<MergePlan | null>(null);
  /** The part whose alignment is charted. */
  let focus = $state(1);
  /** The part picked in the side panel; null for the merged preview. */
  let pickedPart = $state<number | null>(null);
  let preview = $state<number | null>(null);
  /**
   * The part whose own activity the right pane shows: a Stack's picked part,
   * or an Extend's until there is a preview to show its stretch in.
   */
  const shownPart = $derived(pickedPart !== null && (mode === "combine" || preview === null) ? pickedPart : null);
  /** The plan the preview was built from. */
  let built = $state<string | null>(null);
  /** What committing does with the parts: the saved choice until changed here. */
  let sourcesHow = $state<MergeSources>("hide");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let finished = false;
  /** The box around every part's route, for the map to frame them all alike. */
  let routeBounds = $state<Bounds | null>(null);

  const stale = $derived(preview !== null && plan !== null && built !== JSON.stringify(plan));
  /** The setup the preview was last built for by itself, so one that fails is not tried again and again. */
  let autoTried = $state<string | null>(null);
  /** Whether building the preview for the setup by itself failed; it then waits for the button. */
  const autoFailed = $derived(stale && !busy && autoTried === JSON.stringify(plan));

  // Any change to the setup (stream sources, laps, offsets, gaps, order)
  // builds the preview again once the setup rests.
  $effect(() => {
    if (preview === null || !stale || busy || !plan) return;
    const key = JSON.stringify(plan);
    if (key === autoTried) return;
    const timer = setTimeout(() => {
      autoTried = key;
      void run(() => buildPreview());
    }, AUTO_PREVIEW_MS);
    return () => clearTimeout(timer);
  });
  const inLibrary = $derived(order.filter((id) => !$staged.some((s) => s.activity.id === id)));
  /** Parts still waiting in the import review. */
  const incoming = $derived(order.filter((id) => !inLibrary.includes(id)));
  const offsets = $derived(plan ? relativeOffsets(plan) : []);
  const gaps = $derived(plan && setup ? joinGaps(plan, setup.lengths) : []);
  const names = $derived(new Map(setup?.activities.map((a, i) => [a.id, `${i + 1}. ${a.name}`]) ?? []));
  const partShortLabels = $derived(
    new Map(
      setup?.activities.map((a, i) => [
        a.id,
        inLibrary.includes(a.id)
          ? `Existing (${a.format.toUpperCase()})`
          : a.format === "goldencheetah"
            ? "GoldenCheetah"
            : `Incoming #${i + 1} (${a.format.toUpperCase()})`,
      ]) ?? [],
    ),
  );
  const fields = $derived(setup?.fields ?? []);
  const activeFields = $derived(fields.filter((f) => f.conflict || f.values.some((v) => !v.empty)));
  const conflictCount = $derived(fields.filter((f) => f.conflict).length);
  const hasGcPart = $derived(setup?.activities.some((a) => a.format === "goldencheetah") ?? false);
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
  function suggest(autoPreview = false) {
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
      if (autoPreview) {
        await buildPreview();
      }
    });
  }

  onMount(() => {
    if (!inTauri()) return;
    api.settingsGet(MERGE_SOURCES_SETTING).then((v) => (sourcesHow = mergeSourcesFor(parseMergeSources(v), request.noCopies ?? false)));
    suggest(true);
    resolve(request.ids.map((id): DataRequest => ({ kind: "route", activity: id }))).then(
      (rs) => (routeBounds = unionBounds(rs.map((r) => (r.kind === "route" ? r.route.bounds : null)))),
    );
    return onActions({ "merge-mode-toggle": toggleMode, "merge-commit": commitIfReady });
  });

  onDestroy(() => {
    mergeFieldHighlights.set(null);
    mergeExtent.set(null);
    if (preview !== null && !finished) api.mergeDiscard(preview).catch(() => {});
  });

  /**
   * Picks a part; a part after the first also becomes the one whose
   * alignment is charted. Clicks on the part's own controls do neither.
   */
  function pickPart(e: MouseEvent, i: number, id: number) {
    if ((e.target as HTMLElement).closest("input, button, select")) return;
    pickedPart = id;
    if (i > 0) focus = i;
  }

  /** Builds the preview, or brings it up to date, and shows it. */
  const showPreview = () =>
    run(async () => {
      await buildPreview();
      if (mode === "combine") pickedPart = null;
    });

  /** Switches mode and previews the result straight away. */
  function setMode(m: MergeMode) {
    mode = m;
    suggest(true);
  }

  function toggleMode() {
    if (!busy) setMode(mode === "combine" ? "join" : "combine");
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

  /** Takes every stream part `id` has from it. */
  function takeAllStreams(id: number) {
    if (plan && setup) plan = { ...plan, sources: streamsFrom(plan.sources, setup.streams, id) };
  }

  /** The parts sharing a stream with another, which the Streams section can take every stream from. */
  const streamChoices = $derived(
    setup?.activities.filter((a) => setup?.streams.some((s) => s.parts.length > 1 && s.parts.includes(a.id))) ?? [],
  );

  function choiceKey(c: MergeFieldChoice | undefined, fallbackId: number): string {
    if (!c) return `part:${fallbackId}`;
    return c.kind === "combine" ? "combine" : `part:${c.activity}`;
  }

  function setFieldChoiceValue(field: MergeField, choice: MergeFieldChoice) {
    if (!plan) return;
    plan = { ...plan, field_choices: { ...(plan.field_choices ?? {}), [field]: choice } };
    if (preview !== null) void run(() => buildPreview(false));
  }

  function cycleField(f: (typeof fields)[number]) {
    if (!plan) return;
    const current = plan.field_choices?.[f.field] ?? f.recommended;
    setFieldChoiceValue(f.field, nextFieldChoice(f, current));
  }

  /** Prefer a single version (`partId`) across every metadata section, shared stream and laps. */
  function preferWholePart(partId: number) {
    if (!plan || !setup) return;
    const field_choices: Partial<{ [key in MergeField]: MergeFieldChoice }> = {};
    for (const f of setup.fields ?? []) {
      field_choices[f.field] = { kind: "part", activity: partId };
    }
    const sources = mode === "combine" ? streamsFrom(plan.sources, setup.streams, partId) : plan.sources;
    const lapOpt = laps.find((o) => o.source.kind === "part" && o.source.activity === partId);
    plan = {
      ...plan,
      field_choices,
      sources,
      laps: lapOpt ? lapOpt.source : plan.laps,
    };
    if (preview !== null) void run(() => buildPreview(false));
  }

  /** Restores Harrier's automatic per-section recommendation (existing edits win). */
  function resetRecommended() {
    if (!plan || !setup) return;
    const field_choices: Partial<{ [key in MergeField]: MergeFieldChoice }> = {};
    for (const f of setup.fields ?? []) {
      field_choices[f.field] = f.recommended;
    }
    plan = {
      ...plan,
      field_choices,
      sources: { ...setup.plan.sources },
      laps: setup.plan.laps,
    };
    if (preview !== null) void run(() => buildPreview(false));
  }

  async function buildPreview(keepPreviewEdits = true) {
    if (!plan) return;
    const snapshot = $state.snapshot(plan);
    const prev = preview;
    if (!keepPreviewEdits && prev !== null) {
      preview = await api.mergePreview(snapshot, null);
      api.mergeDiscard(prev).catch(() => {});
    } else {
      preview = await api.mergePreview(snapshot, prev);
    }
    built = JSON.stringify(snapshot);
    bumpData();
  }

  // Publish 4-state field diff highlights so the right-hand ActivityPane and
  // Activity Summary colour-code each field in place (orange / blue / red).
  $effect(() => {
    if (preview === null || !setup || !plan) {
      mergeFieldHighlights.set(null);
      return;
    }
    const map: Partial<Record<MergeField, MergeFieldHighlight>> = {};
    for (const f of setup.fields ?? []) {
      const diff = fieldDiffKind(f);
      const choice = plan.field_choices?.[f.field] ?? f.recommended;
      const chosenKey = choiceKey(choice, order[0]);
      let selectedLabel: string;
      if (chosenKey === "combine") {
        selectedLabel = "Combined";
      } else {
        const pickedId = choice.kind === "part" ? choice.activity : order[0];
        const short = partShortLabels.get(pickedId) ?? "Part";
        selectedLabel = short.startsWith("GoldenCheetah") ? "GC" : short.startsWith("Existing") ? "Existing" : short;
      }
      const tooltip = f.values
        .map((v) => `${partShortLabels.get(v.activity) ?? "Part"}: ${v.empty ? "(empty)" : v.display}`)
        .join("\n");
      map[f.field] = {
        diff,
        selectedLabel,
        tooltip: diff === "agree" ? tooltip : `${tooltip}\n\nClick badge to switch between options`,
        onCycle: () => cycleField(f),
      };
    }
    const stretch = mode === "join" && pickedPart !== null ? partStretch(plan, setup.lengths, pickedPart) : null;
    mergeFieldHighlights.set({ previewId: preview, fields: map, stretch });
  });

  // A Stack's parts and preview share one extent, the longest's, so
  // switching between them keeps the plots and the map still.
  $effect(() => {
    if (mode !== "combine" || !setup || !plan) {
      mergeExtent.set(null);
      return;
    }
    mergeExtent.set({
      ids: preview === null ? [...order] : [...order, preview],
      seconds: mergedSpan(plan, setup.lengths),
      metres: Math.max(0, ...setup.activities.map((a) => a.distance_m ?? 0)) || null,
      bounds: routeBounds,
    });
  });

  const commit = () =>
    run(async () => {
      if (preview === null || stale) await buildPreview();
      if (preview === null) return;
      // Every part goes out of reach, hidden or deleted, but library ones kept as copies.
      const removed = sourcesHow === "keep" ? [...incoming] : [...order];
      await api.mergeCommit(preview, order, sourcesHow);
      finished = true;
      notify(mergedMessage(sourcesHow === "keep" ? inLibrary : []));
      // The Activities tab shows the merged activity next.
      selectedActivity.set(preview);
      await loadStaged();
      bumpData();
      ondone(removed);
    });

  /** Merges from the keyboard; false while the Merge button is disabled, so the key press goes on. */
  function commitIfReady() {
    if (busy || !plan) return false;
    void commit();
  }

  /** What the user should know after merging, keeping `kept` as copies. */
  function mergedMessage(kept: number[]): string {
    if (sourcesHow === "hide") return "Merged. To undo it, open the merged activity's Merged from button.";
    if (kept.length === 0) return "Merged.";
    const one = kept.length === 1;
    const tests = kept.some((id) => (setup?.test_intervals[order.indexOf(id)] ?? 0) > 0);
    return (
      `Merged. The ${kept.length} original ${one ? "activity is" : "activities are"} kept as ${one ? "a copy" : "copies"}, ` +
      `so ${one ? "its" : "their"} training load${tests ? " and test efforts for CP fits" : ""} count twice ` +
      `until you delete ${one ? "it" : "them"} from the Activities tab.`
    );
  }

  /** Drops the preview without merging. */
  async function discard() {
    if (preview !== null) await api.mergeDiscard(preview);
    preview = null;
    finished = true;
  }

  /** Drops the preview, then goes on to `then`. */
  const leave = (then: () => void) =>
    run(async () => {
      await discard();
      then();
    });

  /**
   * Imports the new parts as activities of their own instead of merging, and
   * stops a duplicate scan from offering these parts together again.
   */
  const keepApart = () =>
    run(async () => {
      await discard();
      const n = incoming.length;
      await keepSeparate(order);
      notify(`Imported ${n === 1 ? "the new activity" : `${n} new activities`} separately. A duplicate scan won't offer them again.`);
      ondone();
    });
</script>

<div class="screen">
  <header class="row">
    <strong>Merge{request.label ? ` ${request.label}` : ""}</strong>
    {#if total > 1}<span class="muted">{position} of {total}</span>{/if}
    {#if conflictCount > 0}
      <span class="conflict-badge" title="Review highlighted sections below before merging">
        {conflictCount} {conflictCount === 1 ? "conflict" : "conflicts"}
      </span>
    {/if}
    <span class="row" title={`Switch mode${shortcutHint($bindings, "merge-mode-toggle")}`}>
      {#each MODES as m (m)}
        <label><input type="radio" name="mode" disabled={busy} checked={mode === m} onchange={() => setMode(m)} /> {MODE_LABELS[m]}</label>
      {/each}
    </span>
    <span class="grow"></span>
    {#if error}<span class="error">{error}</span>{/if}
    {#if position < total}
      <button
        disabled={busy}
        onclick={() => leave(onexit)}
        title="Leave without merging this or the {total - position} remaining {total - position === 1 ? 'merge' : 'merges'}"
      >Stop merging</button>
    {/if}
    <button disabled={busy} onclick={() => leave(ondone)}>{position < total ? "Skip this merge" : "Cancel"}</button>
    {#if incoming.length > 0}
      <button
        disabled={busy}
        onclick={keepApart}
        title="Don't merge: import the new {incoming.length === 1 ? 'activity' : 'activities'} as {incoming.length === 1 ? 'its own activity' : 'separate activities'}, and don't offer these again as duplicates"
      >Keep separate</button>
    {/if}
    <button disabled={busy || !plan} onclick={showPreview}>{preview === null ? "Preview" : "Update preview"}</button>
    <button class="primary" disabled={busy || !plan} onclick={commit} title={`Merge${shortcutHint($bindings, "merge-commit")}`}>Merge</button>
  </header>
  <div class="body">
    <SplitView name="merge" width={440} max={760}>
      {#snippet side()}
        <div class="setup">
          {#if setup && plan}
            {#snippet partsBlock(curSetup: MergeSetup, curPlan: MergePlan)}
              <p class="muted">
                {#if mode === "combine"}
                  Stacks recordings of the same session side by side: one activity with every stream. Parts are matched on a
                  stream they share where possible, else by start time. The first part is the base: its name, sport and laps
                  are kept, and its streams win unless you choose otherwise below.
                {:else}
                  Extends: recordings of one session one after another, in this order, make one longer activity. Parts that follow one
                  another in time keep the gap between them.
                {/if}
              </p>
              {#each curSetup.activities as a, i (a.id)}
                {@const value = mode === "combine" ? offsets[i] : gaps[i]}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <div
                  class="part"
                  class:focus={mode === "combine" && i === focus}
                  class:picked={pickedPart === a.id}
                  title={mode === "combine" ? "Click to show this file on the right" : "Click to pick out this part's stretch of the preview"}
                  onclick={(e) => pickPart(e, i, a.id)}
                >
                  <div class="row">
                    <span class="bar" style:background={activitySportColour(a)}></span>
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
                    {activityTime(a.start_utc, a.tz_offset_s)} · {duration(curSetup.lengths[i])}{a.device ? ` · ${a.device}` : ""} ·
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
                    <div class="muted">Placed {alignmentText(curPlan.parts[i].alignment)}</div>
                  {/if}
                </div>
              {/each}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div class="part merged" class:picked={pickedPart === null} title="Click to show the whole merged preview on the right" onclick={() => (pickedPart = null)}>
                <div class="row">
                  <span class="bar" style:background="var(--accent)"></span>
                  <strong class="grow">Merged preview</strong>
                </div>
                <div class="muted">
                  {#if preview === null}
                    Not built yet
                  {:else if autoFailed}
                    Could not be updated for this setup
                  {:else if stale}
                    Updating…
                  {:else}
                    {MODE_LABELS[mode]} · {curSetup.activities.length} parts
                  {/if}
                </div>
              </div>
              <div class="row">
                <button disabled={busy} onclick={() => suggest(false)} title="Match the parts again, as at the start">Match again automatically</button>
              </div>
              <p class="muted hint">
                {#if mode === "combine"}
                  Click a part to see its own file on the right: streams, map, laps and details. Click Merged preview to go back.
                {:else}
                  Click a part to pick out its stretch of the preview, the rest dimmed. Click Merged preview to show it all alike.
                {/if}
              </p>
            {/snippet}

            {#if !hasGcPart}
              {@render partsBlock(setup, plan)}
            {/if}

            {#if activeFields.length > 0}
              <div class="row section-head">
                <h4 class="grow">Details &amp; diff</h4>
                {#if conflictCount > 0}<span class="conflict-badge">{conflictCount} {conflictCount === 1 ? "disagreement" : "disagreements"}</span>{/if}
              </div>
              <div class="diff-legend">
                <span><i class="dot orange"></i>Existing only</span>
                <span><i class="dot blue"></i>GC addition</span>
                <span><i class="dot red"></i>Disagreement (click to switch)</span>
                <span><i class="dot neutral"></i>Agrees</span>
              </div>
              <div class="row whole-file">
                {#each setup.activities as a (a.id)}
                  <button
                    disabled={busy}
                    onclick={() => preferWholePart(a.id)}
                    title={`Prefer ${partShortLabels.get(a.id)} for every section, shared stream and laps`}
                  >
                    Prefer {partShortLabels.get(a.id)} (all)
                  </button>
                {/each}
                <button disabled={busy} onclick={resetRecommended} title="Restore Harrier's per-section recommendation (keeping your edits)">
                  Recommended
                </button>
              </div>
              <div class="fields-list">
                {#each activeFields as f (f.field)}
                  {@const diff = fieldDiffKind(f)}
                  {@const currentChoice = plan.field_choices?.[f.field] ?? f.recommended}
                  {@const current = choiceKey(currentChoice, order[0])}
                  {#if diff === "agree"}
                    <div class="field-card agree">
                      <div class="row field-top">
                        <strong>{FIELD_LABELS[f.field]}</strong>
                        <span class="grow muted agreed-val">{f.values[0]?.display || "–"}</span>
                        <span class="muted agree-tag">agrees</span>
                      </div>
                    </div>
                  {:else}
                    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                    <div
                      class="field-card clickable"
                      class:existing-only={diff === "existing_only"}
                      class:incoming-only={diff === "incoming_only"}
                      class:conflict={diff === "conflict"}
                      onclick={() => cycleField(f)}
                      title="Click to switch between options"
                    >
                      <div class="row field-top">
                        <strong>{FIELD_LABELS[f.field]}</strong>
                        {#if diff === "conflict"}
                          <span class="pill red">disagreement</span>
                        {:else if diff === "existing_only"}
                          <span class="pill orange">{current === `part:${f.values[0]?.activity}` ? "existing only" : "dropped"}</span>
                        {:else}
                          <span class="pill blue">{current === `part:${f.values[0]?.activity}` ? "ignored" : "GC addition"}</span>
                        {/if}
                        <span class="grow"></span>
                        {#if diff === "conflict" && (f.field === "notes" || f.field === "keywords")}
                          <button
                            class="mini-combine"
                            class:picked={current === "combine"}
                            onclick={(e) => {
                              e.stopPropagation();
                              setFieldChoiceValue(f.field, { kind: "combine" });
                            }}
                          >Combine both</button>
                        {/if}
                      </div>
                      {#if f.reason}<div class="muted field-reason">{f.reason}</div>{/if}
                      <div class="field-values">
                        {#each f.values as v (v.activity)}
                          {@const picked = current === `part:${v.activity}` || current === "combine"}
                          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                          <div
                            class="field-val selectable"
                            class:picked
                            onclick={(e) => {
                              e.stopPropagation();
                              setFieldChoiceValue(f.field, { kind: "part", activity: v.activity });
                            }}
                          >
                            <span class="val-check">{picked ? "●" : "○"}</span>
                            <span class="muted val-who">
                              {partShortLabels.get(v.activity)}{#if v.edited}<span class="edited-tag">edited</span>{/if}
                            </span>
                            <span class="val-text" class:muted={v.empty}>{v.display || "–"}</span>
                          </div>
                        {/each}
                      </div>
                    </div>
                  {/if}
                {/each}
              </div>
            {/if}

            {#if hasGcPart}
              <details class="streams-details" open>
                <summary>
                  <strong>Parts &amp; alignment</strong>
                  <span class="muted"> — {setup.activities.map((a) => partShortLabels.get(a.id)).join(" + ")}</span>
                </summary>
                <div class="parts-inner">
                  {@render partsBlock(setup, plan)}
                </div>
              </details>
            {/if}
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
              <details class="streams-details" open>
                <summary>
                  <strong>Streams</strong>
                  <span class="muted">
                    — {streamSourcesText(plan, setup.streams, (id) => partShortLabels.get(id) ?? "a part")}
                  </span>
                </summary>
                {#if streamChoices.length > 1}
                  <div class="row whole-file">
                    {#each streamChoices as a (a.id)}
                      <button
                        disabled={busy || allStreamsFrom(plan, setup.streams, a.id)}
                        onclick={() => takeAllStreams(a.id)}
                        title={`Take every stream ${partShortLabels.get(a.id)} has from it`}
                      >
                        All from {partShortLabels.get(a.id)}
                      </button>
                    {/each}
                  </div>
                {/if}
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
              </details>
            {/if}
          {/if}
          <label class="sources-how">After merging, the {order.length} activities merged
            <select bind:value={sourcesHow} disabled={busy}>
              {#each MERGE_SOURCES as s (s)}
                <option value={s} disabled={s === "keep" && (request.noCopies ?? false)}>{MERGE_SOURCES_LABELS[s]}</option>
              {/each}
            </select>
          </label>
          <p class="muted">
            {#if sourcesHow === "hide"}
              They leave the lists, training load and CP fits, and come back if you undo the merge from the merged activity.
            {:else if sourcesHow === "keep"}
              Library activities stay as copies for you to delete; new activities from the review are replaced by the merge.
            {:else}
              They are deleted; their files stay in the library and can be read again from Settings → Auto-import → Ignored files.
            {/if}
          </p>
        </div>
      {/snippet}
      {#if shownPart !== null}
        <ActivityPane id={shownPart} deletable={false}>
          {#snippet actions()}<span class="chip part-chip">part {order.indexOf(shownPart!) + 1} · {partShortLabels.get(shownPart!)}</span>{/snippet}
        </ActivityPane>
      {:else if preview !== null}
        {#if stale}
          <p class="stale row">
            {#if autoFailed}
              <span class="grow">The preview could not be updated for this setup; it shows the last one that worked.</span>
              <button disabled={busy} onclick={showPreview}>Try again</button>
            {:else}
              <span class="grow">Updating the preview…</span>
            {/if}
          </p>
        {/if}
        <ActivityPane id={preview} deletable={false}>
          {#snippet actions()}<span class="chip" style:background="var(--accent)">preview</span>{/snippet}
        </ActivityPane>
      {:else}
        <div class="empty">
          <p class="muted">Set up the merge on the left, then preview it to check every page, the map included, before merging.</p>
          <button class="primary" disabled={busy || !plan} onclick={showPreview}>Preview</button>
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
  .part {
    cursor: pointer;
  }
  /* The card whose activity the right pane shows. */
  .part.picked {
    border-color: var(--fg);
    box-shadow: 0 0 0 1px var(--fg);
  }
  .part-chip {
    background: var(--panel);
    border: 1px solid var(--border);
    color: var(--fg);
  }
  .hint {
    font-size: 0.85em;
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
  .sources-how {
    display: grid;
    gap: 4px;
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
  .section-head {
    align-items: center;
    margin-top: 4px;
  }
  .whole-file {
    flex-wrap: wrap;
    gap: 6px;
  }
  .conflict-badge {
    font-size: 0.8em;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid #dc2626;
    background: rgba(220, 38, 38, 0.14);
    color: #b91c1c;
    white-space: nowrap;
  }
  .diff-legend {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 12px;
    font-size: 0.82em;
    color: var(--muted);
  }
  .diff-legend span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .dot {
    display: inline-block;
    width: 9px;
    height: 9px;
    border-radius: 2px;
  }
  .dot.orange {
    background: #ea580c;
  }
  .dot.blue {
    background: #2563eb;
  }
  .dot.red {
    background: #dc2626;
  }
  .dot.neutral {
    background: var(--border);
  }
  .fields-list {
    display: grid;
    gap: 6px;
  }
  .field-card {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 8px;
    display: grid;
    gap: 4px;
  }
  .field-card.clickable {
    cursor: pointer;
  }
  .field-card.existing-only {
    border: 1.5px solid #ea580c;
    background: rgba(234, 88, 12, 0.09);
  }
  .field-card.incoming-only {
    border: 1.5px solid #2563eb;
    background: rgba(37, 99, 235, 0.09);
  }
  .field-card.conflict {
    border: 1.5px solid #dc2626;
    background: rgba(220, 38, 38, 0.09);
  }
  .field-card.agree {
    padding: 4px 8px;
  }
  .agreed-val {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .agree-tag {
    font-size: 0.8em;
  }
  .pill {
    font-size: 0.78em;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    white-space: nowrap;
  }
  .pill.orange {
    border: 1px solid #ea580c;
    background: rgba(234, 88, 12, 0.16);
    color: #c2410c;
  }
  .pill.blue {
    border: 1px solid #2563eb;
    background: rgba(37, 99, 235, 0.16);
    color: #1d4ed8;
  }
  .pill.red {
    border: 1px solid #dc2626;
    background: rgba(220, 38, 38, 0.16);
    color: #b91c1c;
  }
  .mini-combine {
    font-size: 0.8em;
    padding: 1px 6px;
  }
  .mini-combine.picked {
    background: var(--accent);
    color: var(--accent-fg);
    border-color: var(--accent);
  }
  .field-top {
    gap: 6px;
    align-items: center;
  }
  .field-reason {
    font-size: 0.83em;
  }
  .field-values {
    display: grid;
    gap: 3px;
  }
  .field-val {
    display: flex;
    gap: 6px;
    align-items: baseline;
    font-size: 0.9em;
    padding: 3px 5px;
    border-radius: 4px;
  }
  .field-val.selectable:hover {
    background: rgba(128, 128, 128, 0.12);
  }
  .field-val.picked {
    background: var(--selection);
    font-weight: 500;
  }
  .val-check {
    font-size: 0.8em;
    color: var(--accent);
    flex-shrink: 0;
  }
  .val-who {
    min-width: 112px;
    flex-shrink: 0;
  }
  .val-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .edited-tag {
    margin-left: 4px;
    font-size: 0.8em;
    padding: 0 4px;
    border-radius: 3px;
    background: var(--accent);
    color: var(--accent-fg);
  }
  .streams-details summary {
    cursor: pointer;
    padding: 2px 0;
  }
  .parts-inner {
    display: grid;
    gap: 8px;
    margin-top: 6px;
  }
</style>
