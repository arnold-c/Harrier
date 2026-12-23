<script lang="ts">
  // The backup schedule, picked field by field from values cron takes
  // (lib/backup-schedule), with what it comes to in words and as cron.
  // Every change is passed to `onchange` at once: the cron schedule, or
  // null for none.
  import { DEFAULT_SCHEDULE, FIELD_KEYS, FIELD_LABELS, choicesFor, describe, joinCron, splitCron } from "../../lib/backup-schedule";
  import type { FieldKey } from "../../lib/backup-schedule";

  /** `clock` says whose time the schedule keeps, such as "the server's time". */
  let { value, clock, onchange }: { value: string | null; clock: string; onchange: (cron: string | null) => void } = $props();

  // A schedule that isn't five fields (set before by hand) starts again from the default.
  const fields = $derived(value === null ? null : (splitCron(value) ?? splitCron(DEFAULT_SCHEDULE)));
  const cron = $derived(fields ? joinCron(fields) : null);

  function set(key: FieldKey, v: string) {
    if (fields) onchange(joinCron({ ...fields, [key]: v }));
  }
</script>

<div class="schedule">
  <label class="row">
    <input type="checkbox" checked={value !== null} onchange={(e) => onchange(e.currentTarget.checked ? DEFAULT_SCHEDULE : null)} />
    Back up on a schedule
  </label>
  {#if fields && cron}
    <div class="picks">
      {#each FIELD_KEYS as key (key)}
        <label>
          <span class="muted">{FIELD_LABELS[key]}</span>
          <select value={fields[key]} onchange={(e) => set(key, e.currentTarget.value)}>
            {#each choicesFor(key, fields[key]) as c (c.value)}<option value={c.value}>{c.label}</option>{/each}
          </select>
        </label>
      {/each}
    </div>
    <p class="muted summary">
      {describe(cron) ?? "A custom schedule"}, in {clock}. Cron: <code>{cron}</code>
    </p>
  {/if}
</div>

<style>
  .schedule {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .picks {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 6px 10px;
  }
  .picks label {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .summary {
    margin: 0;
  }
</style>
