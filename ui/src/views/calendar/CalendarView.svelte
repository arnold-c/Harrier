<script lang="ts">
  // Month and week views from one get_calendar call: activity chips by
  // sport, daily load bars, events, note markers and weekly totals.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import { onActions } from "../../app/actions";
  import type { CalendarDay, CalendarView, PlannedView, SportTotal } from "../../api/client";
  import { monthRange, monthTitle, shift, weekRange, weekdayNames } from "../../lib/calendar";
  import type { WeekStart } from "../../lib/calendar";
  import { SPORT_COLOURS, SPORT_LABELS, distance, duration, isoDate, parseDate, weight } from "../../lib/format";
  import { openActivity } from "../../layout/context";
  import { dataVersion, units } from "../../state/context";
  import DayPanel from "./DayPanel.svelte";
  import TodayPanel from "../plan/TodayPanel.svelte";
  import WorkoutLibrary from "../workouts/WorkoutLibrary.svelte";
  import PlannedEditor from "../workouts/PlannedEditor.svelte";
  import { plannedChipText } from "../../lib/workouts";

  let { focus }: { focus: string | null } = $props();

  let mode = $state<"month" | "week">("month");
  let anchor = $state(isoDate(new Date()));
  let weekStart = $state<WeekStart>("mon");
  let view = $state<CalendarView | null>(null);
  let error = $state<string | null>(null);
  let openDay = $state<CalendarDay | null>(null);
  let showLibrary = $state(false);
  let openPlanned = $state<PlannedView | null>(null);

  onMount(() => {
    if (inTauri()) api.settingsGet("calendar_library").then((v) => (showLibrary = v === true));
  });

  function toggleLibrary() {
    showLibrary = !showLibrary;
    if (inTauri()) api.settingsSet("calendar_library", showLibrary);
  }

  onMount(() => {
    if (inTauri()) api.settingsGet("week_start").then((v) => (v === "sun" || v === "sat" || v === "mon") && (weekStart = v));
  });

  $effect(() => {
    if (focus) anchor = focus;
  });

  onMount(() =>
    onActions({
      "calendar-previous": () => (anchor = shift(anchor, mode, -1)),
      "calendar-next": () => (anchor = shift(anchor, mode, 1)),
      "calendar-today": () => (anchor = isoDate(new Date())),
      "calendar-mode": () => (mode = mode === "month" ? "week" : "month"),
    }),
  );

  const span = $derived(mode === "month" ? monthRange(anchor, weekStart) : weekRange(anchor, weekStart));

  $effect(() => {
    void $dataVersion;
    const { from, to } = span;
    if (!inTauri()) return;
    api
      .getCalendar(from, to)
      .then((v) => {
        view = v;
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const weeks = $derived(
    view ? view.weeks.map((w, i) => ({ total: w, days: view!.days.slice(i * 7, i * 7 + 7) })) : [],
  );
  const maxLoad = $derived(Math.max(1, ...(view?.days.map((d) => d.load) ?? [1])));
  const month = $derived(parseDate(anchor).getMonth());
  const today = isoDate(new Date());

  function totalLine(t: SportTotal): string {
    const parts = [duration(t.duration_s)];
    if (t.distance_m > 0) parts.push(distance(t.distance_m, $units));
    if (t.load > 0) parts.push(`${Math.round(t.load)} load`);
    if (t.sets > 0) parts.push(`${t.sets} sets`);
    if (t.tonnage_kg > 0) parts.push(weight(t.tonnage_kg, $units, 0));
    return parts.join(" · ");
  }
</script>

<div class="page">
<div class="calendar">
  <TodayPanel />
  <div class="row bar">
    <button onclick={() => (anchor = shift(anchor, mode, -1))}>‹</button>
    <button onclick={() => (anchor = isoDate(new Date()))}>Today</button>
    <button onclick={() => (anchor = shift(anchor, mode, 1))}>›</button>
    <h2 class="grow">{mode === "month" ? monthTitle(anchor) : `Week of ${span.from}`}</h2>
    <select bind:value={mode}>
      <option value="month">Month</option>
      <option value="week">Week</option>
    </select>
    <button class:active={showLibrary} onclick={toggleLibrary} title="Show the workout library">Workouts</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}

  <div class="grid" class:week={mode === "week"}>
    {#each weekdayNames(weekStart) as d (d)}<div class="head">{d}</div>{/each}
    <div class="head">Week</div>
    {#each weeks as w (w.total.start)}
      {#each w.days as day (day.date)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div
          class="day"
          class:other={mode === "month" && parseDate(day.date).getMonth() !== month}
          class:today={day.date === today}
          onclick={() => (openDay = day)}
        >
          <div class="row top">
            <span class="num">{parseDate(day.date).getDate()}</span>
            {#if day.note}<span title={`${day.note.tags.join(", ")} ${day.note.text}`}>📝</span>{/if}
            <span class="grow"></span>
            {#if day.weight_kg !== null}<span class="muted small">{weight(day.weight_kg, $units)}</span>{/if}
          </div>
          {#each day.events as e (e.id)}
            <div class="event" class:a={e.priority === "A"}>{e.priority ? `${e.priority} · ` : ""}{e.name}</div>
          {/each}
          {#each day.activities as a (a.id)}
            <button
              class="chip-btn"
              style:background={SPORT_COLOURS[a.sport]}
              title={`${a.name} · ${SPORT_LABELS[a.sport]}`}
              onclick={(e) => {
                e.stopPropagation();
                openActivity(a.id);
              }}
            >
              {duration(a.duration_s)}{a.load ? ` · ${Math.round(a.load)}` : ""}{a.is_test ? " · test" : ""}
            </button>
          {/each}
          {#each day.planned as p (p.planned.id)}
            <button
              class="planned"
              class:done={p.planned.activity_id != null}
              class:skipped={p.planned.status === "skipped"}
              style:border-color={SPORT_COLOURS[p.workout.sport]}
              style:color={SPORT_COLOURS[p.workout.sport]}
              title={`Planned: ${p.workout.name}${p.linked ? "" : " (edited for this day)"}${p.planned.notes ? ` — ${p.planned.notes}` : ""}`}
              onclick={(e) => {
                e.stopPropagation();
                openPlanned = p;
              }}
            >
              {#if p.planned.time}{p.planned.time.slice(0, 5)} {/if}{plannedChipText(p)}{#if !p.linked && p.library} ✎{/if}
            </button>
          {/each}
          {#if day.load > 0}<div class="load" style:width="{(100 * day.load) / maxLoad}%"></div>{/if}
        </div>
      {/each}
      <div class="totals">
        {#if w.total.total.count > 0}
          <div><b>{totalLine(w.total.total)}</b></div>
          {#each w.total.by_sport as t (t.sport)}
            <div class="small"><span style:color={t.sport ? SPORT_COLOURS[t.sport] : undefined}>{t.sport ? SPORT_LABELS[t.sport] : ""}</span> {totalLine(t)}</div>
          {/each}
        {:else}
          <span class="muted small">Rest week</span>
        {/if}
        {#if w.total.planned.count > 0}
          <div class="small planned-total">Planned: {totalLine(w.total.planned)}</div>
        {/if}
        {#if w.total.avg_weight_kg !== null}<div class="muted small">⌀ {weight(w.total.avg_weight_kg, $units)}</div>{/if}
      </div>
    {/each}
  </div>
</div>

{#if showLibrary}<WorkoutLibrary onclose={toggleLibrary} />{/if}
</div>

{#if openDay}
  <DayPanel day={openDay} onclose={() => (openDay = null)} onopenplanned={(p) => { openDay = null; openPlanned = p; }} />
{/if}
{#if openPlanned}
  {#key openPlanned.planned.id}
    <PlannedEditor view={openPlanned} onclose={() => (openPlanned = null)} />
  {/key}
{/if}

<style>
  .page {
    display: flex;
    height: 100%;
  }
  .calendar {
    flex: 1;
    min-width: 0;
    padding: 8px;
    height: 100%;
    overflow: auto;
  }
  .bar {
    margin-bottom: 6px;
  }
  h2 {
    margin: 0;
    font-size: calc(17px * var(--font-scale, 1));
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr)) 200px;
    gap: 2px;
  }
  .head {
    color: var(--muted);
    padding: 2px 4px;
  }
  .day {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    min-height: 92px;
    padding: 3px;
    cursor: pointer;
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .grid.week .day {
    min-height: 240px;
  }
  .day.other {
    opacity: 0.5;
  }
  .day.today {
    border-color: var(--accent);
  }
  .num {
    font-weight: 600;
  }
  .small {
    font-size: calc(11px * var(--font-scale, 1));
  }
  .chip-btn {
    color: #fff;
    border: none;
    border-radius: 4px;
    padding: 0 5px;
    font-size: calc(11px * var(--font-scale, 1));
    text-align: left;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .planned {
    border: 1px dashed;
    border-radius: 4px;
    background: transparent;
    padding: 0 5px;
    font-size: calc(11px * var(--font-scale, 1));
    text-align: left;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .planned.done {
    border-style: solid;
    opacity: 0.6;
  }
  .planned.skipped {
    text-decoration: line-through;
    opacity: 0.5;
  }
  .planned-total {
    color: var(--muted);
    border-top: 1px dashed var(--border);
    margin-top: 2px;
  }
  .event {
    font-size: calc(11px * var(--font-scale, 1));
    border-left: 3px solid var(--muted);
    padding-left: 3px;
  }
  .event.a {
    border-color: var(--danger);
    font-weight: 600;
  }
  .load {
    position: absolute;
    left: 0;
    bottom: 0;
    height: 3px;
    background: var(--accent);
    border-radius: 0 2px 0 6px;
  }
  .totals {
    background: var(--panel-2);
    border-radius: 6px;
    padding: 4px;
    font-size: calc(12px * var(--font-scale, 1));
  }
</style>
