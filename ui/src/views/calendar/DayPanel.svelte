<script lang="ts">
  // One day: weight and other body metrics, the day note with tags, the
  // day's events, and a form for a manual activity.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { BodyMetric, CalendarDay, LibraryWorkout, PlannedView, Sport } from "../../api/client";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, fromKg, parseDate, toKg, weight } from "../../lib/format";
  import { bumpData, units } from "../../state/context";
  import { openActivity } from "../../layout/context";
  import { newWorkout, plannedChipText } from "../../lib/workouts";
  import WorkoutEditor from "../workouts/WorkoutEditor.svelte";

  let {
    day,
    onclose,
    onopenplanned,
  }: { day: CalendarDay; onclose: () => void; onopenplanned: (p: PlannedView) => void } = $props();

  let library = $state<LibraryWorkout[]>([]);
  let pick = $state("");
  let writing = $state<LibraryWorkout | null>(null);
  let writeSport = $state<Sport>("run");

  onMount(async () => {
    try {
      library = await api.workoutsList();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function taper(eventId: number, apply: boolean) {
    try {
      const changed = await api.eventsTaper(eventId, apply);
      error = changed.length ? null : "No planned workouts in the days before to taper.";
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function placePicked() {
    if (!pick) return;
    try {
      await api.plannedPlace(day.date, null, pick);
      bumpData();
      onclose();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const KINDS: [string, string][] = [
    ["body_fat", "Body fat %"],
    ["resting_hr", "Resting HR"],
    ["hrv", "HRV (ms)"],
    ["sleep_h", "Sleep (h)"],
  ];
  const UNITS: Record<string, string> = { body_fat: "%", resting_hr: "bpm", hrv: "ms", sleep_h: "h" };
  const TAGS = ["sick", "travel", "poor-sleep", "stress", "rest-day"];

  let metrics = $state<BodyMetric[]>([]);
  let weightText = $state("");
  let other = $state<Record<string, string>>({});
  let note = $state("");
  let tags = $state<string[]>([]);
  let manual = $state({ sport: "strength" as Sport, minutes: 45, rpe: 6, name: "", notes: "", km: "" });
  let error = $state<string | null>(null);

  onMount(async () => {
    note = day.note?.text ?? "";
    tags = [...(day.note?.tags ?? [])];
    try {
      metrics = await api.bodyMetricsList([], day.date, day.date);
      const w = metrics.find((m) => m.kind === "weight");
      weightText = w ? fromKg(w.value, $units).toFixed(1) : "";
      other = Object.fromEntries(KINDS.map(([k]) => [k, String(metrics.find((m) => m.kind === k)?.value ?? "")]));
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function saveMetric(kind: string, text: string, unit: string, convert = (v: number) => v) {
    const existing = metrics.find((m) => m.kind === kind);
    if (!text.trim()) {
      if (existing?.id) await api.bodyMetricsDelete(existing.id);
      return;
    }
    const value = Number(text.replace(",", "."));
    if (!Number.isFinite(value)) throw new Error(`${kind} must be a number`);
    await api.bodyMetricsUpsert({ id: existing?.id ?? null, date: day.date, time: null, kind, value: convert(value), unit, source: "manual" });
  }

  async function save() {
    try {
      await saveMetric("weight", weightText, "kg", (v) => toKg(v, $units));
      for (const [k] of KINDS) await saveMetric(k, other[k] ?? "", UNITS[k]);
      await api.upsertDayNote({ date: day.date, text: note, tags });
      bumpData();
      onclose();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function addManual() {
    try {
      const id = await api.createManualActivity({
        date: day.date,
        time: null,
        sport: manual.sport,
        sub_sport: null,
        name: manual.name.trim() || null,
        duration_s: manual.minutes * 60,
        distance_m: manual.km ? Number(manual.km) * 1000 : null,
        rpe: manual.rpe,
        notes: manual.notes,
      });
      bumpData();
      onclose();
      openActivity(id);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function toggleTag(t: string) {
    tags = tags.includes(t) ? tags.filter((x) => x !== t) : [...tags, t];
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal day">
    <div class="row">
      <h3 class="grow">{parseDate(day.date).toLocaleDateString(undefined, { weekday: "long", day: "numeric", month: "long", year: "numeric" })}</h3>
      <button onclick={onclose}>Close</button>
    </div>
    {#if error}<p class="error">{error}</p>{/if}

    {#if day.activities.length}
      <h4>Activities</h4>
      {#each day.activities as a (a.id)}
        <div><a href="#top" onclick={(e) => { e.preventDefault(); onclose(); openActivity(a.id); }}>{a.name}</a></div>
      {/each}
    {/if}
    {#if day.events.length}
      <h4>Events</h4>
      {#each day.events as e (e.id)}
        <div class="row">
          <span class="grow">{e.priority ? `${e.priority} · ` : ""}{e.name} <span class="muted">{e.kind}</span></span>
          {#if e.priority && e.id != null}
            <button title="Shorten the planned workouts in the days before by the event's priority" onclick={() => taper(e.id!, true)}>Taper</button>
            <button onclick={() => taper(e.id!, false)}>Remove taper</button>
          {/if}
        </div>
      {/each}
    {/if}

    <h4>Planned</h4>
    {#each day.planned as p (p.planned.id)}
      <div><a href="#top" onclick={(e) => { e.preventDefault(); onopenplanned(p); }}>{plannedChipText(p)}</a></div>
    {/each}
    <div class="row">
      <select bind:value={pick} class="grow">
        <option value="">Add a library workout…</option>
        {#each library as w (w.id)}<option value={w.id}>{SPORT_LABELS[w.workout.sport]} · {w.workout.name}</option>{/each}
      </select>
      <button disabled={!pick} onclick={placePicked}>Add to calendar</button>
    </div>
    <div class="row">
      <span class="muted grow">Or write one for this day:</span>
      <select bind:value={writeSport}>
        {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
      </select>
      <button onclick={() => (writing = newWorkout(writeSport))}>Write workout</button>
    </div>

    <h4>Body</h4>
    <div class="grid">
      <label>Weight ({$units === "imperial" ? "lb" : "kg"}) <input bind:value={weightText} inputmode="decimal" /></label>
      {#each KINDS as [k, label] (k)}
        <label>{label} <input bind:value={other[k]} inputmode="decimal" /></label>
      {/each}
    </div>
    {#if day.weight_kg !== null}<p class="muted">Recorded: {weight(day.weight_kg, $units)}</p>{/if}

    <h4>Day note</h4>
    <textarea rows="3" bind:value={note} placeholder="Sleep, illness, travel…"></textarea>
    <div class="row tags">
      {#each TAGS as t (t)}
        <label class:on={tags.includes(t)}><input type="checkbox" checked={tags.includes(t)} onchange={() => toggleTag(t)} /> {t}</label>
      {/each}
    </div>
    <div class="row"><span class="grow"></span><button class="primary" onclick={save}>Save day</button></div>

    <h4>Add manual activity</h4>
    <div class="grid">
      <label>Sport
        <select bind:value={manual.sport}>
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
        </select>
      </label>
      <label>Name <input bind:value={manual.name} placeholder="optional" /></label>
      <label>Minutes <input type="number" min="1" bind:value={manual.minutes} /></label>
      <label>Distance (km) <input bind:value={manual.km} inputmode="decimal" placeholder="optional" /></label>
      <label>RPE <input type="number" min="1" max="10" bind:value={manual.rpe} /></label>
      <label>Notes <input bind:value={manual.notes} /></label>
    </div>
    <div class="row"><span class="grow"></span><button onclick={addManual}>Add activity</button></div>
  </div>
</div>

{#if writing}
  <WorkoutEditor
    title={`New workout for ${day.date}`}
    initial={writing}
    date={day.date}
    actions={[
      {
        label: "Add to calendar",
        primary: true,
        run: async (w) => {
          await api.plannedPlaceOwn(day.date, null, w.workout);
          bumpData();
          writing = null;
          onclose();
        },
      },
    ]}
    onclose={() => (writing = null)}
  />
{/if}

<style>
  .day {
    width: 520px;
  }
  h4 {
    margin: 12px 0 4px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px 12px;
  }
  .grid label {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  textarea {
    width: 100%;
  }
  .tags {
    flex-wrap: wrap;
    margin: 4px 0;
  }
  .tags label.on {
    font-weight: 600;
  }
</style>
