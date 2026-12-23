<script lang="ts">
  // Edits one workout two ways at once: the step editor and the text
  // format. Either updates the other: steps print to text (unless the text
  // is being typed), and valid text replaces the steps. A profile chart and
  // the estimate follow the draft, resolved on `date`; dragging the chart's
  // steps edits the draft a third way. The caller supplies
  // the save actions, so the same editor serves library and planned
  // workouts. The dialog keeps a fixed height: the steps and the text fill
  // what the fields and chart leave, each scrolling on its own, and the
  // arrow beside the steps folds the step editor away, leaving the text.
  import { onDestroy, type Snippet } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { LibraryWorkout, ParseError, Sport, WorkoutItem, WorkoutPreview } from "../../api/bindings";
  import { escapeClose } from "../../lib/escape";
  import { saveFile } from "../../lib/dialog";
  import { notify } from "../../lib/ask";
  import { SPORT_LABELS, SUB_SPORTS, distance, duration, subSportLabel } from "../../lib/format";
  import { cloneWorkout, type EditorAction } from "../../lib/workouts";
  import { sportUnits, workoutStepsShown } from "../../state/context";
  import StepList from "./StepList.svelte";
  import WorkoutChart from "./WorkoutChart.svelte";

  let {
    title,
    initial,
    date,
    readonly = false,
    note = null,
    extra,
    actions,
    onclose,
  }: {
    title: string;
    initial: LibraryWorkout;
    date: string;
    readonly?: boolean;
    note?: string | null;
    /** More fields under the workout's own, such as a planned day's date. */
    extra?: Snippet;
    actions: EditorAction[];
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let draft = $state<LibraryWorkout>(cloneWorkout(initial));
  let text = $state("");
  let textError = $state<ParseError | null>(null);
  let textFocused = $state(false);
  let preview = $state<WorkoutPreview | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  // svelte-ignore state_referenced_locally
  let tagsText = $state((initial.tags ?? []).join(", "));

  let parseTimer: ReturnType<typeof setTimeout> | undefined;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => {
    clearTimeout(parseTimer);
    clearTimeout(previewTimer);
  });

  const sport = $derived(draft.workout.sport);

  // Steps → text, unless the user is typing in the text.
  $effect(() => {
    const items = $state.snapshot(draft.workout.items) as WorkoutItem[];
    const s = sport;
    if (textFocused || !inTauri()) return;
    api.workoutTextPrint(items, s).then((t) => {
      if (!textFocused) {
        text = t;
        textError = null;
      }
    });
  });

  // The draft → its preview.
  $effect(() => {
    const w = $state.snapshot(draft.workout);
    clearTimeout(previewTimer);
    if (!inTauri()) return;
    previewTimer = setTimeout(() => {
      api
        .workoutPreview(w as LibraryWorkout["workout"], date)
        .then((p) => (preview = p))
        .catch((e) => (error = errorMessage(e)));
    }, 200);
  });

  function onText(value: string) {
    text = value;
    clearTimeout(parseTimer);
    parseTimer = setTimeout(async () => {
      const parsed = await api.workoutTextParse(value, sport);
      textError = parsed.error;
      if (parsed.items) draft.workout.items = parsed.items;
    }, 300);
  }

  function setSport(s: Sport) {
    draft.workout.sport = s;
    draft.workout.pool_length_m = s === "swim" ? (draft.workout.pool_length_m ?? 25) : null;
  }

  /** Saves the draft as a FIT workout file for a device. */
  async function exportFit() {
    error = null;
    try {
      const target = await saveFile("FIT workout", ["fit"], `${date} ${draft.workout.name.replace(/[\\/:*?"<>|]/g, "-")}.fit`);
      if (!target) return;
      await api.workoutExportFit($state.snapshot(draft.workout) as LibraryWorkout["workout"], date, target.path);
      await target.finish();
      notify(`Saved to ${target.where}`);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function run(a: EditorAction) {
    busy = true;
    error = null;
    try {
      draft.tags = tagsText
        .split(",")
        .map((t) => t.trim())
        .filter(Boolean);
      await a.run($state.snapshot(draft) as LibraryWorkout);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal modal-centred editor">
    <div class="row">
      <h3 class="grow">{title}</h3>
      <button onclick={onclose}>Close</button>
    </div>
    {#if note}<p class="muted">{note}</p>{/if}
    {#if error}<p class="error">{error}</p>{/if}

    <div class="body">
      <div class="top">
        <div class="fields">
          <label>Name <input bind:value={draft.workout.name} disabled={readonly} /></label>
          <label
            >Sport
            <select value={draft.workout.sport} disabled={readonly} onchange={(e) => setSport((e.target as HTMLSelectElement).value as Sport)}>
              {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
            </select>
          </label>
          <label
            >Sub-sport
            <select
              value={draft.workout.sub_sport ?? ""}
              disabled={readonly}
              onchange={(e) => (draft.workout.sub_sport = (e.target as HTMLSelectElement).value || null)}
            >
              <option value="">Any</option>
              {#each SUB_SPORTS[sport] as s (s)}<option value={s}>{subSportLabel(s)}</option>{/each}
            </select>
          </label>
          {#if sport === "swim"}
            <label>Pool (m) <input type="number" min="1" bind:value={draft.workout.pool_length_m} disabled={readonly} /></label>
          {/if}
          <label class="wide">Tags <input bind:value={tagsText} placeholder="threshold, key" disabled={readonly} /></label>
          <label class="wide">Description <textarea rows="2" bind:value={draft.workout.description} disabled={readonly}></textarea></label>
        </div>
        {#if extra}{@render extra()}{/if}

        {#if preview}
          <WorkoutChart
            steps={preview.steps}
            {sport}
            items={draft.workout.items}
            pool={draft.workout.pool_length_m}
            {readonly}
            onchange={(items) => (draft.workout.items = items)}
          />
          <p class="summary">
            {duration(preview.estimate.duration_s)}
            {#if preview.estimate.distance_m > 0}· {distance(preview.estimate.distance_m, $sportUnits(sport, draft.workout.sub_sport))}{/if}
            {#if sport === "strength"}
              · sRPE load {Math.round(preview.estimate.session_rpe_load)}
            {:else}
              · TSS {Math.round(preview.estimate.tss)} · IF {preview.estimate.intensity_factor.toFixed(2)}
              {#if preview.estimate.hrtss != null}· hrTSS {Math.round(preview.estimate.hrtss)}{/if}
              {#if preview.estimate.trimp != null}· TRIMP {Math.round(preview.estimate.trimp)}{/if}
            {/if}
            <span class="muted">(thresholds on {date})</span>
          </p>
        {/if}
      </div>

      {#snippet foldButton()}
        <button
          class="fold"
          aria-expanded={$workoutStepsShown}
          aria-label={$workoutStepsShown ? "Hide the step editor" : "Show the step editor"}
          title={$workoutStepsShown ? "Fold away the step editor, leaving the text" : "Show the step editor"}
          onclick={() => workoutStepsShown.update((v) => !v)}>{$workoutStepsShown ? "◀" : "▶"}</button
        >
      {/snippet}

      <div class="panes" class:folded={!$workoutStepsShown}>
        {#if $workoutStepsShown}
          <div class="pane">
            <div class="pane-head"><h4 class="grow">Steps</h4>{@render foldButton()}</div>
            <div class="scroll">
              <StepList root={draft.workout.items} {sport} {readonly} onchange={(items) => (draft.workout.items = items)} />
            </div>
          </div>
        {/if}
        <div class="pane">
          <div class="pane-head">{#if !$workoutStepsShown}{@render foldButton()}{/if}<h4>Text</h4></div>
          <textarea
            class="code"
            spellcheck="false"
            value={text}
            readonly={readonly}
            onfocus={() => (textFocused = true)}
            onblur={() => (textFocused = false)}
            oninput={(e) => onText((e.target as HTMLTextAreaElement).value)}
          ></textarea>
          {#if textError}
            <p class="error">Line {textError.line}: {textError.message}</p>
          {:else}
            <p class="muted small">
              Sections like <code>Main 4x</code> open repeats; <code>- 8m 95-105% CP</code>, <code>- 5km 4:30/km</code>,
              <code>- Recover 3m Z1</code>, <code>- 20m Z2 HR "note"</code>, <code>- Squat 5reps RIR 2</code>. Indent to nest.
            </p>
          {/if}
        </div>
      </div>
    </div>

    <div class="row actions">
      <button title="Save as a FIT workout file for a watch or bike computer, targets in your numbers on this date" onclick={exportFit}>Export FIT…</button>
      <span class="grow"></span>
      {#each actions as a (a.label)}
        <button class:primary={a.primary} class:danger={a.danger} title={a.title} disabled={busy} onclick={() => run(a)}>{a.label}</button>
      {/each}
    </div>
  </div>
</div>

<style>
  /* A fixed size, centred and capped to the window like the settings
     dialog (`modal-centred`), so the header and actions stay in view on
     any screen. */
  .editor {
    width: min(1100px, 94vw);
    max-width: none;
    height: calc(100vh - 2 * var(--modal-gap));
    max-height: none;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  /* Rows: the fields and chart at their height, then the panes in what is
     left. Only on a window too short for even the panes' minimum does the
     body scroll as a whole. */
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: grid;
    grid-template-rows: auto minmax(260px, 1fr);
  }
  .pane-head {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  /* A small arrow at the steps' right edge, pointing the way they fold:
     left folds the step editor away; right, beside the text, brings it
     back. */
  .fold {
    padding: 0 6px;
    line-height: 1.2;
    border: none;
    background: none;
    color: var(--muted);
    font-weight: 600;
  }
  .fold:hover {
    color: inherit;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 6px 10px;
    margin-bottom: 8px;
  }
  .fields label {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .fields .wide {
    grid-column: span 2;
  }
  .panes {
    min-height: 0;
    display: grid;
    grid-template-columns: 3fr 2fr;
    grid-template-rows: minmax(0, 1fr);
    gap: 10px;
  }
  .panes.folded {
    grid-template-columns: 1fr;
  }
  .pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .pane h4 {
    margin: 4px 0;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .code {
    flex: 1;
    width: 100%;
    box-sizing: border-box;
    min-height: 120px;
    resize: none;
    font-family: ui-monospace, Menlo, monospace;
    font-size: calc(12px * var(--font-scale, 1));
  }
  .summary {
    margin: 4px 0;
  }
  .small {
    font-size: calc(11px * var(--font-scale, 1));
  }
  .actions {
    margin-top: 8px;
  }
</style>
