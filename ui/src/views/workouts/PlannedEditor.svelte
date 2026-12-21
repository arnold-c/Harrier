<script lang="ts">
  // Opens a planned workout in the workout editor. Saving changes this day
  // only (it keeps its own copy) unless “Save to workout” changes the
  // library workout, which linked days from today on follow. The day's
  // date, time, notes and skipped state save with any action.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Activity, EditScope, LibraryWorkout, PlannedView, Workout } from "../../api/bindings";
  import { duration } from "../../lib/format";
  import { askConfirm } from "../../lib/ask";
  import { describePlanned, plannedPatch, sameWorkout, type EditorAction } from "../../lib/workouts";
  import { bumpData } from "../../state/context";
  import WorkoutEditor from "./WorkoutEditor.svelte";

  let { view, onclose }: { view: PlannedView; onclose: () => void } = $props();

  let dayActivities = $state<Activity[]>([]);
  let variants = $state<LibraryWorkout[]>([]);
  let linkError = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    dayActivities = await api.listActivities({ from: view.planned.date, to: view.planned.date });
    if (view.library) variants = await api.workoutsVariants(view.library.id);
  });

  async function switchVariant(workoutId: string) {
    try {
      await api.plannedSwitchVariant(view.planned.id!, workoutId);
      bumpData();
      onclose();
    } catch (e) {
      linkError = errorMessage(e);
    }
  }

  async function linkActivity(value: string) {
    try {
      await api.plannedLinkActivity(view.planned.id!, value ? Number(value) : null);
      bumpData();
      onclose();
    } catch (e) {
      linkError = errorMessage(e);
    }
  }

  // svelte-ignore state_referenced_locally
  let meta = $state({
    date: view.planned.date,
    time: view.planned.time?.slice(0, 5) ?? "",
    notes: view.planned.notes ?? "",
    skipped: view.planned.status === "skipped",
  });

  const id = $derived(view.planned.id!);
  const initial = $derived<LibraryWorkout>({
    id: view.library?.id ?? "",
    version: view.library?.version ?? 0,
    builtin: false,
    derived_from: null,
    tags: [],
    workout: view.workout,
  });

  /** Saves the workout in `scope` when it changed (or always for the library scopes), then the day's fields. */
  async function save(draft: Workout, scope: EditScope) {
    let current = view;
    if (scope !== "this_day" || !sameWorkout(draft, view.workout)) {
      current = await api.plannedEdit(id, draft, scope);
    }
    await api.plannedUpdate(plannedPatch(current.planned, meta));
    bumpData();
    onclose();
  }

  const actions = $derived.by((): EditorAction[] => {
    const out: EditorAction[] = [
      {
        label: "Remove from calendar",
        title: "Take this workout off the day; the library workout stays",
        danger: true,
        run: async () => {
          if (!(await askConfirm("Remove this workout from the calendar? The library workout stays.", { action: "Remove", danger: true }))) return;
          await api.plannedDelete(id);
          bumpData();
          onclose();
        },
      },
    ];
    if (!view.linked && view.library) {
      out.push({
        label: "Revert to library",
        title: `Follow “${view.library.name}” again, dropping this day's changes`,
        run: async () => {
          await api.plannedRelink(id);
          bumpData();
          onclose();
        },
      });
    }
    out.push({
      label: "Save as new workout",
      title: "Add this workout to the library; this day follows it",
      run: (w) => save(w.workout, "new_workout"),
    });
    if (view.library && !view.library.builtin) {
      out.push({
        label: "Save to workout",
        title: `Change “${view.library.name}” in the library; linked days from today on follow`,
        run: (w) => save(w.workout, "workout"),
      });
    }
    out.push({ label: "Save this day", primary: true, run: (w) => save(w.workout, "this_day") });
    return out;
  });
</script>

{#snippet dayFields()}
  <div class="day-fields">
    <label>Date <input type="date" bind:value={meta.date} /></label>
    <label>Time <input type="time" bind:value={meta.time} /></label>
    <label class="wide">Day notes <input bind:value={meta.notes} placeholder="For this day only" /></label>
    <label class="check"><input type="checkbox" bind:checked={meta.skipped} /> Skipped</label>
  </div>
  <div class="done row">
    <label>
      Done by
      <select value={view.planned.activity_id ?? ""} onchange={(e) => linkActivity((e.target as HTMLSelectElement).value)}>
        <option value="">Not done</option>
        {#each dayActivities as a (a.id)}<option value={a.id}>{a.name} ({duration(a.duration_s)})</option>{/each}
      </select>
    </label>
    {#if variants.length > 1}
      <label>
        Variant
        <select value={view.library?.id ?? ""} onchange={(e) => switchVariant((e.target as HTMLSelectElement).value)}>
          {#each variants as w (w.id)}<option value={w.id}>{w.variant ?? "Standard"}</option>{/each}
        </select>
      </label>
    {/if}
    {#if (view.planned.taper_scale ?? 1) < 1}
      <span class="muted">Tapered to {Math.round((view.planned.taper_scale ?? 1) * 100)}% for an event</span>
    {/if}
    {#if view.compliance}
      {@const c = view.compliance}
      <span class="muted">
        {duration(c.actual_duration_s)} of {duration(c.planned_duration_s)}
        {#if c.actual_load != null}· load {Math.round(c.actual_load)} of {Math.round(c.planned_load)}{/if}
        · <b>{Math.round(c.score * 100)}%</b> to plan
      </span>
    {/if}
    {#if linkError}<span class="error">{linkError}</span>{/if}
  </div>
{/snippet}

<WorkoutEditor
  title={`${view.planned.date} · ${view.workout.name}`}
  note={describePlanned(view)}
  {initial}
  date={meta.date}
  extra={dayFields}
  {actions}
  {onclose}
/>

<style>
  .day-fields {
    display: grid;
    grid-template-columns: 1fr 1fr 2fr auto;
    gap: 6px 10px;
    align-items: end;
    margin-bottom: 8px;
  }
  .day-fields label {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .done {
    gap: 10px;
    margin-bottom: 8px;
  }
  .day-fields .check {
    flex-direction: row;
    align-items: center;
    gap: 4px;
  }
</style>
