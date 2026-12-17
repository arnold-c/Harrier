<script lang="ts">
  // Above the calendar: findings about the plan ahead (to the end of the
  // shown range) and planned workouts of the last two weeks that nothing
  // did, each with skip, move to the next free day, or shift the plan.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { PlanCheck, PlannedView, Reschedule } from "../../api/bindings";
  import { addDays, isoDate } from "../../lib/format";
  import { bumpData, dataVersion } from "../../state/context";

  let { to }: { to: string } = $props();

  let checks = $state<PlanCheck[]>([]);
  let missed = $state<PlannedView[]>([]);
  let open = $state(true);
  let error = $state<string | null>(null);

  $effect(() => {
    void $dataVersion;
    const end = to;
    if (!inTauri()) return;
    const today = isoDate(new Date());
    Promise.all([end >= today ? api.planChecks(end) : Promise.resolve([]), api.plannedMissed(addDays(today, -14))])
      .then(([c, m]) => {
        checks = c;
        missed = m;
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  async function reschedule(p: PlannedView, how: Reschedule) {
    try {
      await api.plannedReschedule(p.planned.id!, how);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const warnings = $derived(checks.filter((c) => c.severity === "warning").length);
</script>

{#if checks.length || missed.length || error}
  <div class="alerts">
    <button class="toggle" onclick={() => (open = !open)}>
      {open ? "▾" : "▸"} Plan checks: {warnings} warning{warnings === 1 ? "" : "s"}, {checks.length - warnings} note{checks.length - warnings === 1 ? "" : "s"}{#if missed.length}, {missed.length} missed{/if}
    </button>
    {#if open}
      {#if error}<p class="error">{error}</p>{/if}
      {#each missed as p (p.planned.id)}
        <div class="row missed">
          <span class="grow">Missed {p.planned.date}: {p.workout.name}</span>
          <button onclick={() => reschedule(p, { action: "next_free_day" })}>Next free day</button>
          <button title="Move it and the rest of its plan a day later" onclick={() => reschedule(p, { action: "shift", days: 1 })}>Shift plan +1 day</button>
          <button onclick={() => reschedule(p, { action: "skip" })}>Skip</button>
        </div>
      {/each}
      {#each checks as c, i (i)}
        <div class="row check" class:warning={c.severity === "warning"}>
          <span class="date">{c.date}</span>
          <span class="grow">{c.message}</span>
        </div>
      {/each}
    {/if}
  </div>
{/if}

<style>
  .alerts {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 4px 6px;
    margin-bottom: 6px;
    background: var(--panel);
    font-size: calc(12px * var(--font-scale, 1));
  }
  .toggle {
    border: none;
    background: none;
    padding: 0;
    font-weight: 600;
  }
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 1px 0;
  }
  .date {
    color: var(--muted);
    width: 84px;
  }
  .check.warning {
    color: var(--danger);
  }
  .missed {
    color: var(--danger);
  }
</style>
