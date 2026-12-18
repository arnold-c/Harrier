<script lang="ts">
  // Picks the activity, or group of activities such as a triathlon, an
  // event links to from those near its date. Keeps a link to an activity
  // outside that window.
  import { api, inTauri } from "../../api/client";
  import type { Activity } from "../../api/bindings";
  import { SPORT_LABELS, activityDate, addDays, duration } from "../../lib/format";
  import { kindTitle } from "../../lib/groups";
  import { groupViews } from "../../state/groups";

  /** Days either side of the date to offer. */
  const WINDOW_DAYS = 3;

  let {
    date,
    value = $bindable(),
    group = $bindable(),
  }: { date: string; value: number | null; group?: number | null } = $props();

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
  const groupOptions = $derived.by(() => {
    const [from, to] = [addDays(date, -WINDOW_DAYS), addDays(date, WINDOW_DAYS)];
    return $groupViews.filter((v) => {
      if (v.group.id === group) return true;
      const c = v.combined;
      if (!c) return false;
      const day = activityDate(c.start_utc, c.tz_offset_s);
      return day >= from && day <= to;
    });
  });
  const selected = $derived(group ? `g:${group}` : value !== null ? `a:${value}` : "");

  function label(a: Activity): string {
    const day = activityDate(a.start_utc, a.tz_offset_s);
    return `${day} · ${a.name} · ${SPORT_LABELS[a.sport] ?? a.sport} · ${duration(a.duration_s)}`;
  }

  function choose(v: string) {
    const id = Number(v.slice(2));
    value = v.startsWith("a:") ? id : null;
    group = v.startsWith("g:") ? id : null;
  }
</script>

<select value={selected} onchange={(e) => choose((e.target as HTMLSelectElement).value)}>
  <option value="">None</option>
  {#if groupOptions.length}
    <optgroup label="Sessions in parts">
      {#each groupOptions as v (v.group.id)}
        {@const c = v.combined}
        <option value={`g:${v.group.id}`}>
          {c ? `${activityDate(c.start_utc, c.tz_offset_s)} · ` : ""}{v.group.name} · {kindTitle(v.group.kind)}{c ? ` · ${duration(c.duration_s)}` : ""}
        </option>
      {/each}
    </optgroup>
    <optgroup label="Activities">
      {#each options as a (a.id)}<option value={`a:${a.id}`}>{label(a)}</option>{/each}
    </optgroup>
  {:else}
    {#each options as a (a.id)}<option value={`a:${a.id}`}>{label(a)}</option>{/each}
  {/if}
</select>
{#if options.length === 0 && groupOptions.length === 0}
  <span class="muted">No activities within {WINDOW_DAYS} days of this date.</span>
{/if}
