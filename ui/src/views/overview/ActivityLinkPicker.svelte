<script lang="ts">
  // Picks the activity an event links to from those near its date. Keeps a
  // link to an activity outside that window.
  import { api, inTauri } from "../../api/client";
  import type { Activity } from "../../api/bindings";
  import { SPORT_LABELS, activityDate, addDays, duration } from "../../lib/format";

  /** Days either side of the date to offer. */
  const WINDOW_DAYS = 3;

  let { date, value = $bindable() }: { date: string; value: number | null } = $props();

  let nearby = $state<Activity[]>([]);
  let linked = $state<Activity | null>(null);

  $effect(() => {
    if (!inTauri() || !date) return;
    void api
      .listActivities({ from: addDays(date, -WINDOW_DAYS), to: addDays(date, WINDOW_DAYS), limit: 200 })
      .then((list) => (nearby = list))
      .catch(() => (nearby = []));
  });

  $effect(() => {
    const id = value;
    if (!inTauri() || id === null || nearby.some((a) => a.id === id)) {
      linked = null;
      return;
    }
    void api
      .getActivity(id)
      .then((d) => (linked = d.activity))
      .catch(() => (linked = null));
  });

  const options = $derived(linked ? [linked, ...nearby] : nearby);

  function label(a: Activity): string {
    const day = activityDate(a.start_utc, a.tz_offset_s);
    return `${day} · ${a.name} · ${SPORT_LABELS[a.sport] ?? a.sport} · ${duration(a.duration_s)}`;
  }
</script>

<select
  value={value === null ? "" : String(value)}
  onchange={(e) => {
    const v = (e.target as HTMLSelectElement).value;
    value = v ? Number(v) : null;
  }}
>
  <option value="">None</option>
  {#each options as a (a.id)}<option value={String(a.id)}>{label(a)}</option>{/each}
</select>
{#if options.length === 0}
  <span class="muted">No activities within {WINDOW_DAYS} days of this date.</span>
{/if}
