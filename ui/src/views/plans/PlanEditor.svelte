<script lang="ts">
  // Edits a plan or plan template two ways at once, like the workout
  // editor: phases and their weekly slots, and the plan text. A plan also
  // has a start, or an event to end on. Below them, the workouts the draft
  // lays out on its calendar (a template from a preview start), each
  // opening to show the workout itself, and the capacity forecast with the
  // draft saved. A workout opens in the workout editor from there: saved to
  // the library workout itself, or as a new workout the slot then uses. A
  // slot can also get a workout made from scratch. The caller supplies the
  // save actions.
  import { onDestroy, type Snippet } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Event, LibraryWorkout, ParseError, PlanPhase, PlanSpec, PlannedView } from "../../api/bindings";
  import { askText, notify } from "../../lib/ask";
  import { draggable, dropzone, type DragPayload } from "../../lib/drag";
  import { clickSelect, modifiersOf, type Selection } from "../../lib/selection";
  import { newWorkout, type EditorAction } from "../../lib/workouts";
  import { bumpData, dataVersion } from "../../state/context";
  import WorkoutEditor from "../workouts/WorkoutEditor.svelte";
  import { SPORT_LABELS, addDays } from "../../lib/format";
  import type { Span } from "../../lib/calendar";
  import { plannedEntries } from "../../lib/plan-calendar";
  import {
    DAY_NAMES,
    PHASE_KINDS,
    copyName,
    cycleOf,
    mondayOf,
    moveToWeek,
    newPhase,
    newSlot,
    parsePattern,
    patternText,
    phaseMarks,
    planEnd,
    rotationGroups,
    slotOf,
    slotWeek,
    startForEnd,
    today,
    totalWeeks,
    weekdayOf,
    weeksOf,
    withCycle,
    type PlanAction as Action,
    type SlotRef,
  } from "../../lib/plans";
  import CalendarWithDetail from "../plan/CalendarWithDetail.svelte";
  import PlanCalendar from "../plan/PlanCalendar.svelte";
  import PlanForecast from "../plan/PlanForecast.svelte";
  import WorkoutDetail from "../plan/WorkoutDetail.svelte";


  let {
    title,
    spec,
    start = null,
    eventId = null,
    planId = null,
    isPlan = false,
    events = [],
    workouts,
    readonly = false,
    note = null,
    header,
    actions,
    onclose,
  }: {
    title: string;
    spec: PlanSpec;
    start?: string | null;
    eventId?: number | null;
    /** The saved plan being edited, whose workouts the draft replaces. */
    planId?: number | null;
    isPlan?: boolean;
    events?: Event[];
    workouts: LibraryWorkout[];
    readonly?: boolean;
    note?: string | null;
    /** More under the note, such as how an imported plan was laid out. */
    header?: Snippet;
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
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => {
    clearTimeout(parseTimer);
    clearTimeout(previewTimer);
  });

  /** Where a template's calendar starts: next Monday. */
  let previewStart = $state(addDays(mondayOf(today()), 7));
  let preview = $state<PlannedView[]>([]);
  let previewError = $state<string | null>(null);
  let span = $state<Span>("4w");
  let anchor = $state(today());
  let selectedKey = $state<string | null>(null);
  /**
   * The workout open in the workout editor (a new one has no id), the slot
   * it is for, the date its targets resolve on, and the calendar day it was
   * opened from.
   */
  let editingWorkout = $state<{ workout: LibraryWorkout; slot: SlotRef | null; date: string; day: string | null } | null>(null);

  const sorted = $derived([...workouts].sort((a, b) => a.workout.sport.localeCompare(b.workout.sport) || a.workout.name.localeCompare(b.workout.name)));
  const event = $derived(events.find((e) => e.id === planEvent) ?? null);
  const effectiveStart = $derived(event && !planStart ? startForEnd(draft, event.date) : planStart);
  const weeks = $derived(effectiveStart ? weeksOf(draft, effectiveStart) : []);
  /** Where the calendar lays the draft out from. */
  const calendarStart = $derived(isPlan ? effectiveStart : previewStart);
  const entries = $derived(plannedEntries(preview));
  const selected = $derived.by(() => {
    const i = entries.findIndex((e) => e.key === selectedKey);
    return i >= 0 ? preview[i] : null;
  });
  const selectedSlot = $derived(
    selected?.planned.workout_id && calendarStart
      ? slotOf(draft, calendarStart, selected.planned.date, selected.planned.workout_id, selected.planned.time ?? null)
      : null,
  );
  const marks = $derived([
    ...(calendarStart ? phaseMarks(draft, calendarStart) : []),
    ...events.map((e) => ({ date: e.date, text: `${e.priority ? `${e.priority} · ` : ""}${e.name}`, strong: e.priority === "A" || e.id === planEvent })),
  ]);

  // The calendar opens on the plan's first week, and follows a new start.
  $effect(() => {
    if (calendarStart) anchor = calendarStart;
  });

  // Lay the draft out again when it or a workout it uses changes.
  $effect(() => {
    void $dataVersion;
    const spec = $state.snapshot(draft) as PlanSpec;
    const from = calendarStart;
    clearTimeout(previewTimer);
    if (!from || !inTauri()) return;
    previewTimer = setTimeout(() => {
      api
        .plansPreview(spec, from)
        .then((v) => {
          preview = v;
          previewError = null;
        })
        .catch((e) => (previewError = errorMessage(e)));
    }, 300);
  });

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
      if (parsed.phases) {
        draft.phases = parsed.phases;
        slotSel = noSlots;
      }
    }, 300);
  }

  function movePhase(i: number, by: number) {
    const j = i + by;
    if (j < 0 || j >= draft.phases.length) return;
    const ps = [...draft.phases];
    [ps[i], ps[j]] = [ps[j], ps[i]];
    draft.phases = ps;
    slotSel = noSlots;
  }

  async function editWorkout(v: PlannedView) {
    const id = v.planned.workout_id;
    if (!id) return;
    const slot = selectedSlot;
    try {
      editingWorkout = { workout: await api.workoutsGet(id), slot, date: v.planned.date, day: v.planned.date };
    } catch (e) {
      previewError = errorMessage(e);
    }
  }

  // Slots selected to drag to another week of their phase's rotation,
  // keyed "phase:slot", in the order they are listed.
  let slotSel = $state<Selection>({ chosen: [], anchor: null });
  const slotKey = (phase: number, slot: number) => `${phase}:${slot}`;
  const slotOrder = $derived(draft.phases.flatMap((p, i) => rotationGroups(p).flatMap((g) => g.slots.map((j) => slotKey(i, j)))));

  /** What dragging slot `j` of phase `i` carries: the phase's selected slots when it is one, else it alone. */
  function slotDrag(i: number, j: number): DragPayload {
    const chosen = slotSel.chosen.includes(slotKey(i, j))
      ? slotSel.chosen.filter((k) => k.startsWith(`${i}:`)).map((k) => Number(k.split(":")[1]))
      : [j];
    const name = workouts.find((w) => w.id === draft.phases[i].slots[j].workout_id)?.workout.name ?? "Workout";
    return { kind: "slots", phase: i, slots: chosen, label: chosen.length > 1 ? `${chosen.length} workouts` : name };
  }

  /** Moves dragged slots to week `week` of phase `i`'s rotation; slots of other phases stay. */
  function dropSlots(pl: DragPayload, i: number, week: number | null) {
    if (pl.kind !== "slots" || pl.phase !== i) return;
    draft.phases[i] = moveToWeek(draft.phases[i], pl.slots, week);
  }

  function addSlot(i: number, week: number | null) {
    const phase = draft.phases[i];
    phase.slots = [...phase.slots, newSlot(sorted[0].id, 1, week)];
  }

  const noSlots: Selection = { chosen: [], anchor: null };

  /** Clears the selected slots on a press anywhere but a drag handle. */
  function pressOutside(e: PointerEvent) {
    if (slotSel.chosen.length && !(e.target as Element | null)?.closest?.(".handle")) slotSel = noSlots;
  }

  function escapeSlots(e: KeyboardEvent) {
    if (e.key === "Escape" && slotSel.chosen.length) slotSel = noSlots;
  }

  /** Removes a slot; the selection, keyed by position, starts again. */
  function removeSlot(i: number, j: number) {
    const phase = draft.phases[i];
    phase.slots = phase.slots.filter((_, k) => k !== j);
    slotSel = noSlots;
  }

  /** Opens a new workout for `slot`, of the sport of the workout it has now. */
  function newWorkoutFor(slot: SlotRef, day: string | null = null) {
    const current = workouts.find((w) => w.id === draft.phases[slot.phase].slots[slot.slot].workout_id);
    editingWorkout = { workout: newWorkout(current?.workout.sport ?? "bike"), slot, date: day ?? calendarStart ?? today(), day };
  }

  /** Has the slot use workout `id` every week of its phase, keeping `day`, if any, shown. */
  function useInSlot(slot: SlotRef, id: string, day: string | null) {
    draft.phases[slot.phase].slots[slot.slot].workout_id = id;
    if (day) selectedKey = `${day}|${id}|0`;
  }

  /** Tells that the slot's new workout is in the library but the draft is not saved. */
  function toldUsed(name: string) {
    notify(`Added “${name}” to the library for this slot. Save the ${isPlan ? "plan" : "template"} to keep the change.`);
  }

  function workoutActions(lib: LibraryWorkout, slot: SlotRef | null, day: string | null): EditorAction[] {
    const done = () => {
      editingWorkout = null;
      bumpData();
    };
    if (!lib.id) {
      return [
        {
          label: slot ? "Save and use in this slot" : "Save workout",
          title: "Add it to the workout library, and use it in this slot every week of its phase",
          primary: true,
          run: async (w) => {
            const saved = await api.workoutsSave(w);
            if (slot) {
              useInSlot(slot, saved.id, day);
              toldUsed(saved.workout.name);
            }
            done();
          },
        },
      ];
    }
    const out: EditorAction[] = [
      {
        label: slot ? "Save as new workout for this slot" : "Save as new workout",
        title: slot
          ? "Add a copy to the workout library under a name, and use it in this slot every week of its phase"
          : "Add a copy to the workout library under a name",
        primary: lib.builtin,
        run: async (w) => {
          const name = await askText("Name of the new workout", copyName(lib.workout.name, w.workout.name));
          if (!name) return;
          const saved = await api.workoutsSave({ ...w, id: "", builtin: false, derived_from: lib.id, workout: { ...w.workout, name } });
          if (slot) {
            useInSlot(slot, saved.id, day);
            toldUsed(name);
          }
          done();
        },
      },
    ];
    if (!lib.builtin) {
      out.push({
        label: "Save to workout",
        title: "Change the library workout itself: every plan, template and planned day from today that follows it changes too",
        primary: true,
        run: async (w) => {
          await api.workoutsSave(w);
          done();
        },
      });
    }
    return out;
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

<svelte:window onpointerdown={pressOutside} onkeydown={escapeSlots} />

<section class="plan-editor">
  <div class="row">
    <h3 class="grow">{title}</h3>
    {#each actions as a (a.label)}
      <button class:primary={a.primary} class:danger={a.danger} title={a.title} disabled={busy} onclick={() => run(a)}>{a.label}</button>
    {/each}
    <button onclick={onclose} title="Back to the plans and templates; unsaved changes are dropped">Close</button>
  </div>
  {#if note}<p class="muted">{note}</p>{/if}
  {@render header?.()}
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
      <label title="The plan's first day, on any day of the week; its weeks run from that weekday">
        Starts on <input type="date" bind:value={planStart} placeholder={effectiveStart ?? ""} />
      </label>
    {:else}
      <label title="Templates have no dates; the calendar below lays this one out from here">
        Preview from <input type="date" bind:value={previewStart} />
      </label>
    {/if}
    <label class="wide">Description <textarea rows="2" bind:value={draft.description} disabled={readonly}></textarea></label>
  </div>
  <p class="muted">
    {totalWeeks(draft)} weeks{#if effectiveStart}: {DAY_NAMES[weekdayOf(effectiveStart)]} {effectiveStart} to {DAY_NAMES[weekdayOf(planEnd(draft, effectiveStart))]}
      {planEnd(draft, effectiveStart)}, each week running {DAY_NAMES[weekdayOf(effectiveStart)]} to {DAY_NAMES[(weekdayOf(effectiveStart) + 6) % 7]}{/if}.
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
              <button title="Remove phase" onclick={() => {
                    draft.phases = draft.phases.filter((_, j) => j !== i);
                    slotSel = noSlots;
                  }}>✕</button>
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
            <label class="muted" title="Have the workouts differ from week to week, repeating every this many weeks; the rotation starts again with each phase">
              Repeat every
              <input
                type="number"
                min="1"
                class="num"
                value={cycleOf(phase)}
                disabled={readonly}
                onchange={(e) => (draft.phases[i] = withCycle(phase, Number((e.target as HTMLInputElement).value)))}
              />
              week{cycleOf(phase) === 1 ? "" : "s"}
            </label>
          </div>
          {#each rotationGroups(phase) as g (g.week ?? 0)}
            {@const rotating = cycleOf(phase) > 1}
            <div
              class="week-group"
              class:rotating
              use:dropzone={{ accepts: ["slots"], ondrop: (pl) => dropSlots(pl, i, g.week) }}
            >
              {#if rotating}
                <div class="group muted">{g.label}{#if g.week !== null} of {cycleOf(phase)}{/if}</div>
              {/if}
              {#each g.slots as j (j)}
                <div class="row slot" class:selected={slotSel.chosen.includes(slotKey(i, j))}>
                  {#if rotating && !readonly}
                    <button
                      class="handle"
                      title="Drag to another week. Click to select; shift-click selects a range, ⌘-click adds or removes one"
                      use:draggable={slotDrag(i, j)}
                      onclick={(e) => (slotSel = clickSelect(slotSel, slotOrder, slotKey(i, j), modifiersOf(e)))}>⠿</button
                    >
                  {/if}
                  <select bind:value={phase.slots[j].day} disabled={readonly}>
                    {#each DAY_NAMES as d, k (d)}<option value={k}>{d}</option>{/each}
                  </select>
                  <input
                    type="time"
                    value={phase.slots[j].time?.slice(0, 5) ?? ""}
                    disabled={readonly}
                    onchange={(e) => {
                      const v = (e.target as HTMLInputElement).value;
                      phase.slots[j].time = v ? `${v}:00` : null;
                    }}
                  />
                  <select class="grow" bind:value={phase.slots[j].workout_id} disabled={readonly}>
                    {#each sorted as w (w.id)}<option value={w.id}>{SPORT_LABELS[w.workout.sport]} · {w.workout.name}</option>{/each}
                  </select>
                  {#if !readonly}<button title="Make a new workout for this slot" onclick={() => newWorkoutFor({ phase: i, slot: j })}>New…</button>{/if}
                  <label class="muted" title="Untick to leave this workout out of the progression"><input type="checkbox" bind:checked={phase.slots[j].progress} disabled={readonly} /> progress</label>
                  {#if !readonly}<button title="Remove" onclick={() => removeSlot(i, j)}>✕</button>{/if}
                </div>
              {/each}
              {#if !readonly && sorted.length}
                <button onclick={() => addSlot(i, g.week)}>+ Slot{g.week !== null ? ` in week ${g.week}` : ""}</button>
              {/if}
            </div>
          {/each}
        </div>
      {/each}
      {#if !readonly}<button onclick={() => (draft.phases = [...draft.phases, newPhase("build")])}>+ Phase</button>{/if}

      {#if weeks.length}
        <h4>Weeks</h4>
        <div class="weeks">
          {#each weeks as w (w.start)}
            <div class="week" title={`${w.start} · ${w.phase} · ×${w.factor}`}>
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
          <code>Tue 06:30 "Threshold 2×20"</code> or <code>Sat #builtin:bike-long-3h fixed</code>. Add
          <code>cycle=2</code> to a phase and <code>week=1</code> or <code>week=2</code> to its slots to alternate weeks.
        </p>
      {/if}
    </div>
  </div>

  <h4>Calendar</h4>
  {#if previewError}<p class="error">{previewError}</p>{/if}
  {#if calendarStart}
    {@const home = calendarStart}
    <CalendarWithDetail open={selected !== null}>
      {#snippet calendar()}
        <PlanCalendar
          {entries}
          {marks}
          bind:span
          bind:anchor
          {home}
          homeLabel="Plan start"
          selected={selectedKey}
          onselect={(e) => (selectedKey = selectedKey === e.key ? null : e.key)}
        />
      {/snippet}
      {#snippet detail()}
        {#if selected}
          {@const v = selected}
          <WorkoutDetail view={v} onclose={() => (selectedKey = null)}>
            {#snippet actions()}
              {#if !readonly && v.planned.workout_id}
                <button onclick={() => editWorkout(v)} title="Edit the workout's steps, targets and description">Edit…</button>
              {/if}
            {/snippet}
          </WorkoutDetail>
          {#if selectedSlot}
            {@const phase = draft.phases[selectedSlot.phase]}
            {@const slot = phase.slots[selectedSlot.slot]}
            {@const ref = selectedSlot}
            {@const week = slotWeek(phase, slot)}
            <label class="slot-workout">
              <span class="muted">
                Workout in this slot: {phase.name}, every {DAY_NAMES[slot.day]}{#if week !== null}
                  of week {week} in its {cycleOf(phase)}-week rotation{/if}
              </span>
              <span class="row">
                <select class="grow" bind:value={slot.workout_id} disabled={readonly} onchange={(ev) => (selectedKey = `${v.planned.date}|${(ev.currentTarget as HTMLSelectElement).value}|0`)}>
                  {#each sorted as w (w.id)}<option value={w.id}>{SPORT_LABELS[w.workout.sport]} · {w.workout.name}</option>{/each}
                </select>
                {#if !readonly}<button title="Make a new workout for this slot" onclick={() => newWorkoutFor(ref, v.planned.date)}>New…</button>{/if}
              </span>
            </label>
          {/if}
        {/if}
      {/snippet}
    </CalendarWithDetail>
  {:else}
    <p class="muted">Choose a start or an event to end on to lay the plan out.</p>
  {/if}

  <PlanForecast
    spec={draft}
    start={calendarStart}
    replacing={planId}
    note={isPlan
      ? "With this plan saved as it is now: the calendar's planned workouts, with this draft's in place of the plan's own."
      : `With this template made into a plan from ${previewStart}, alongside the workouts already planned on the calendar.`}
  />
</section>

{#if editingWorkout}
  {@const e = editingWorkout}
  {@const scaled = selected && ((selected.planned.volume_scale ?? 1) !== 1 || (selected.planned.intensity_scale ?? 1) !== 1)}
  <WorkoutEditor
    title={!e.workout.id ? "New workout" : `${e.workout.builtin ? "Built-in workout" : "Workout"}: ${e.workout.workout.name}`}
    note={!e.workout.id
      ? "Saved to your workout library; the plan scales it week by week."
      : [
          e.workout.builtin ? "Built-in workouts stay as they are; save your changes as a new workout." : "Saving to the workout changes it everywhere it is used.",
          scaled ? "This is the workout before the plan scales it week by week." : "",
        ]
          .filter(Boolean)
          .join(" ")}
    initial={e.workout}
    date={e.date}
    actions={workoutActions(e.workout, e.slot, e.day)}
    onclose={() => (editingWorkout = null)}
  />
{/if}

<style>
  .plan-editor {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .plan-editor > h4 {
    margin: 6px 0 0;
  }
  .group {
    font-size: calc(11px * var(--font-scale, 1));
    font-weight: 600;
    margin-top: 4px;
  }
  .week-group {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .week-group > button {
    align-self: flex-start;
  }
  .week-group.rotating {
    border: 1px dashed transparent;
    border-radius: 4px;
    padding: 2px 4px 4px;
  }
  .slot.selected {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
    border-radius: 4px;
  }
  .handle {
    cursor: grab;
    padding: 0 4px;
    border-color: transparent;
    background: transparent;
    color: var(--muted);
  }
  .slot-workout {
    display: flex;
    flex-direction: column;
    gap: 2px;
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
</style>
