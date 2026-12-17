<script lang="ts">
  // Edits a plan or plan template two ways at once, like the workout
  // editor: phases and their weekly slots, and the plan text. A plan also
  // has a start, or an event to end on. The caller supplies the save
  // actions.
  import { onDestroy } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Event, LibraryWorkout, ParseError, PlanPhase, PlanSpec } from "../../api/bindings";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS } from "../../lib/format";
  import {
    DAY_NAMES,
    PHASE_KINDS,
    newPhase,
    newSlot,
    parsePattern,
    patternText,
    planEnd,
    startForEnd,
    totalWeeks,
    weeksOf,
    type PlanAction as Action,
  } from "../../lib/plans";


  let {
    title,
    spec,
    start = null,
    eventId = null,
    isPlan = false,
    events = [],
    workouts,
    readonly = false,
    note = null,
    actions,
    onclose,
  }: {
    title: string;
    spec: PlanSpec;
    start?: string | null;
    eventId?: number | null;
    isPlan?: boolean;
    events?: Event[];
    workouts: LibraryWorkout[];
    readonly?: boolean;
    note?: string | null;
    actions: Action[];
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let draft = $state<PlanSpec>(JSON.parse(JSON.stringify(spec)));
  // svelte-ignore state_referenced_locally
  let planStart = $state<string | null>(start);
  // svelte-ignore state_referenced_locally
  let planEvent = $state<number | null>(eventId);
  let text = $state("");
  let textError = $state<ParseError | null>(null);
  let textFocused = $state(false);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let parseTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => clearTimeout(parseTimer));

  const sorted = $derived([...workouts].sort((a, b) => a.workout.sport.localeCompare(b.workout.sport) || a.workout.name.localeCompare(b.workout.name)));
  const event = $derived(events.find((e) => e.id === planEvent) ?? null);
  const effectiveStart = $derived(event && !planStart ? startForEnd(draft, event.date) : planStart);
  const weeks = $derived(effectiveStart ? weeksOf(draft, effectiveStart) : []);

  $effect(() => {
    const phases = $state.snapshot(draft.phases) as PlanPhase[];
    if (textFocused || !inTauri()) return;
    api.planTextPrint(phases).then((t) => {
      if (!textFocused) {
        text = t;
        textError = null;
      }
    });
  });

  function onText(value: string) {
    text = value;
    clearTimeout(parseTimer);
    parseTimer = setTimeout(async () => {
      const parsed = await api.planTextParse(value);
      textError = parsed.error;
      if (parsed.phases) draft.phases = parsed.phases;
    }, 300);
  }

  function movePhase(i: number, by: number) {
    const j = i + by;
    if (j < 0 || j >= draft.phases.length) return;
    const ps = [...draft.phases];
    [ps[i], ps[j]] = [ps[j], ps[i]];
    draft.phases = ps;
  }

  async function run(a: Action) {
    busy = true;
    error = null;
    try {
      await a.run({ spec: $state.snapshot(draft) as PlanSpec, start: planStart, eventId: planEvent });
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal plan-editor">
    <div class="row">
      <h3 class="grow">{title}</h3>
      <button onclick={onclose}>Close</button>
    </div>
    {#if note}<p class="muted">{note}</p>{/if}
    {#if error}<p class="error">{error}</p>{/if}

    <div class="fields">
      <label>Name <input bind:value={draft.name} disabled={readonly} /></label>
      {#if isPlan}
        <label
          >Ends on event
          <select value={planEvent ?? ""} onchange={(e) => (planEvent = (e.target as HTMLSelectElement).value ? Number((e.target as HTMLSelectElement).value) : null)}>
            <option value="">None</option>
            {#each events as ev (ev.id)}<option value={ev.id}>{ev.date} · {ev.priority ? `${ev.priority} · ` : ""}{ev.name}</option>{/each}
          </select>
        </label>
        <label>Starts <input type="date" bind:value={planStart} placeholder={effectiveStart ?? ""} /></label>
      {/if}
      <label class="wide">Description <textarea rows="2" bind:value={draft.description} disabled={readonly}></textarea></label>
    </div>
    <p class="muted">
      {totalWeeks(draft)} weeks{#if effectiveStart}: {effectiveStart} to {planEnd(draft, effectiveStart)}{/if}.
      {#if isPlan}Saving lays workouts out again from today; days you edited, did or skipped stay.{/if}
    </p>

    <div class="panes">
      <div class="pane">
        {#each draft.phases as phase, i (i)}
          <div class="phase">
            <div class="row">
              <input class="name" bind:value={phase.name} disabled={readonly} />
              <select bind:value={phase.kind} disabled={readonly}>
                {#each PHASE_KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}
              </select>
              <label class="muted"><input type="number" min="1" class="num" bind:value={phase.weeks} disabled={readonly} /> weeks</label>
              {#if !readonly}
                <span class="grow"></span>
                <button title="Move up" onclick={() => movePhase(i, -1)}>↑</button>
                <button title="Move down" onclick={() => movePhase(i, 1)}>↓</button>
                <button title="Remove phase" onclick={() => (draft.phases = draft.phases.filter((_, j) => j !== i))}>✕</button>
              {/if}
            </div>
            <div class="row">
              <label class="muted"
                >Week pattern
                <input
                  class="pattern"
                  value={patternText(phase.pattern)}
                  disabled={readonly}
                  title="Volume factor of each week in turn; below 1 is a recovery week"
                  onchange={(e) => {
                    const p = parsePattern((e.target as HTMLInputElement).value);
                    if (p) phase.pattern = p;
                  }}
                />
              </label>
              <label class="muted">Volume <input type="number" step="0.5" class="num" bind:value={phase.volume_pct} disabled={readonly} /> %/wk</label>
              <label class="muted">Intensity <input type="number" step="0.5" class="num" bind:value={phase.intensity_pct} disabled={readonly} /> %/wk</label>
            </div>
            {#each phase.slots as slot, j (j)}
              <div class="row slot">
                <select bind:value={slot.day} disabled={readonly}>
                  {#each DAY_NAMES as d, k (d)}<option value={k}>{d}</option>{/each}
                </select>
                <input
                  type="time"
                  value={slot.time?.slice(0, 5) ?? ""}
                  disabled={readonly}
                  onchange={(e) => {
                    const v = (e.target as HTMLInputElement).value;
                    slot.time = v ? `${v}:00` : null;
                  }}
                />
                <select class="grow" bind:value={slot.workout_id} disabled={readonly}>
                  {#each sorted as w (w.id)}<option value={w.id}>{SPORT_LABELS[w.workout.sport]} · {w.workout.name}</option>{/each}
                </select>
                <label class="muted" title="Untick to leave this workout out of the progression"><input type="checkbox" bind:checked={slot.progress} disabled={readonly} /> progress</label>
                {#if !readonly}<button title="Remove" onclick={() => (phase.slots = phase.slots.filter((_, k) => k !== j))}>✕</button>{/if}
              </div>
            {/each}
            {#if !readonly && sorted.length}
              <button onclick={() => (phase.slots = [...phase.slots, newSlot(sorted[0].id)])}>+ Slot</button>
            {/if}
          </div>
        {/each}
        {#if !readonly}<button onclick={() => (draft.phases = [...draft.phases, newPhase("build")])}>+ Phase</button>{/if}

        {#if weeks.length}
          <h4>Weeks</h4>
          <div class="weeks">
            {#each weeks as w (w.monday)}
              <div class="week" title={`${w.monday} · ${w.phase} · ×${w.factor}`}>
                <div class="bar" style:height="{Math.min(100, w.factor * 60)}%" class:easy={w.factor < 1}></div>
              </div>
            {/each}
          </div>
        {/if}
      </div>
      <div class="pane">
        <h4>Text</h4>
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
            <code>Phase "Base" 6w kind=base pattern=1,1,1,0.6 volume=+8%</code>, then slots like
            <code>Tue 06:30 "Threshold 2×20"</code> or <code>Sat #builtin:bike-long-3h fixed</code>.
          </p>
        {/if}
      </div>
    </div>

    <div class="row actions">
      <span class="grow"></span>
      {#each actions as a (a.label)}
        <button class:primary={a.primary} class:danger={a.danger} title={a.title} disabled={busy} onclick={() => run(a)}>{a.label}</button>
      {/each}
    </div>
  </div>
</div>

<style>
  .plan-editor {
    width: min(1150px, 96vw);
    max-height: 92vh;
    overflow: auto;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px 10px;
  }
  .fields label {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .fields .wide {
    grid-column: span 3;
  }
  .panes {
    display: grid;
    grid-template-columns: 3fr 2fr;
    gap: 10px;
  }
  .phase {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px;
    margin-bottom: 6px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .name {
    width: 160px;
    font-weight: 600;
  }
  .num {
    width: 60px;
  }
  .pattern {
    width: 130px;
  }
  .code {
    width: 100%;
    min-height: 360px;
    font-family: ui-monospace, Menlo, monospace;
    font-size: calc(12px * var(--font-scale, 1));
  }
  .weeks {
    display: flex;
    gap: 2px;
    height: 50px;
    align-items: flex-end;
  }
  .week {
    flex: 1;
    height: 100%;
    display: flex;
    align-items: flex-end;
  }
  .bar {
    width: 100%;
    background: var(--accent);
    border-radius: 2px 2px 0 0;
  }
  .bar.easy {
    opacity: 0.4;
  }
  .small {
    font-size: calc(11px * var(--font-scale, 1));
  }
  .actions {
    margin-top: 8px;
  }
</style>
