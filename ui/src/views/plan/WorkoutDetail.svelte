<script lang="ts">
  // A planned workout as a plan lays it out on its day: what it comes to,
  // its profile with targets resolved on the day, and its steps as text.
  // The caller may add buttons and lines about where it comes from.
  import type { Snippet } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { PlannedView, WorkoutPreview } from "../../api/bindings";
  import { SPORT_COLOURS, SPORT_LABELS, duration, parseDate } from "../../lib/format";
  import WorkoutChart from "../workouts/WorkoutChart.svelte";

  let { view, actions, onclose }: { view: PlannedView; actions?: Snippet; onclose?: () => void } = $props();

  let preview = $state<WorkoutPreview | null>(null);
  let text = $state("");
  let error = $state<string | null>(null);

  $effect(() => {
    const { workout, planned } = view;
    if (!inTauri()) return;
    Promise.all([api.workoutPreview(workout, planned.date), api.workoutTextPrint(workout.items, workout.sport)])
      .then(([p, t]) => {
        preview = p;
        text = t;
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const w = $derived(view.workout);
  const e = $derived(view.estimate);
  const pct = (v: number | undefined) => Math.round((v ?? 1) * 100);
  const scaled = $derived((view.planned.volume_scale ?? 1) !== 1 || (view.planned.intensity_scale ?? 1) !== 1);
  const day = $derived(parseDate(view.planned.date).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "short" }));
</script>

<section class="detail" style:--sport-colour={SPORT_COLOURS[w.sport]}>
  <div class="row">
    <h4 class="grow">{w.name}</h4>
    {@render actions?.()}
    {#if onclose}<button onclick={onclose} title="Close">✕</button>{/if}
  </div>
  <p class="muted">
    {day}{#if view.planned.time} · {view.planned.time.slice(0, 5)}{/if} · {SPORT_LABELS[w.sport]}
    {#if view.library && view.library.name !== w.name}· from “{view.library.name}”{/if}
  </p>
  <p class="figures">
    {duration(e.duration_s)}
    {#if e.distance_m > 0}· {(e.distance_m / 1000).toFixed(1)} km{/if}
    {#if w.sport === "strength"}· {Math.round(e.session_rpe_load)} sRPE load{:else if e.tss > 0}· {Math.round(e.tss)} TSS · IF {e.intensity_factor.toFixed(2)}{/if}
  </p>
  {#if scaled}
    <p class="muted">Scaled by the plan: volume {pct(view.planned.volume_scale)}%, intensity {pct(view.planned.intensity_scale)}%.</p>
  {/if}
  {#if w.description}<p class="description">{w.description}</p>{/if}
  {#if error}<p class="error">{error}</p>{/if}
  {#if preview && preview.steps.length}<WorkoutChart steps={preview.steps} sport={w.sport} />{/if}
  {#if text}<pre class="code">{text}</pre>{/if}
</section>

<style>
  .detail {
    border: 1px solid var(--border);
    border-top: 4px solid var(--sport-colour);
    border-radius: 8px;
    padding: 8px 10px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  h4 {
    margin: 0;
  }
  p {
    margin: 0;
  }
  .figures {
    font-weight: 600;
  }
  .description {
    font-size: calc(12px * var(--font-scale, 1));
    white-space: pre-wrap;
  }
  .code {
    margin: 0;
    padding: 6px;
    background: var(--panel-2);
    border-radius: 4px;
    font-family: ui-monospace, Menlo, monospace;
    font-size: calc(11px * var(--font-scale, 1));
    white-space: pre-wrap;
    max-height: 260px;
    overflow: auto;
  }
</style>
