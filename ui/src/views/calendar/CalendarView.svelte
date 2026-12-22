<script lang="ts">
  // Week, 2- and 4-week, and 1- to 3-month views from one get_calendar
  // call; week views scroll a week at a time (also by swiping sideways),
  // month views a month. Shows activity chips by sport, daily load bars,
  // events, note markers, planned workouts and weekly totals. Workouts
  // drag from the library sidebar onto a day (or, in the week view, an
  // hour); planned workouts drag between days, and Alt-drag copies them.
  // Shift- or Cmd-clicking planned workouts picks several; right-clicking
  // one offers to delete it, or every one picked.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import { onActions } from "../../app/actions";
  import type { CalendarDay, CalendarView, PlannedView, SportTotal } from "../../api/client";
  import { SPANS, dayLabel, inSpan, monthShade, shiftSpan, spanRange, spanTitle, weekdayNames } from "../../lib/calendar";
  import { wheelScroll } from "../../lib/wheel-scroll";
  import type { Span, WeekStart } from "../../lib/calendar";
  import { SPORT_COLOURS, SPORT_LABELS, distance, duration, isoDate, weight } from "../../lib/format";
  import { activitySportColour, activitySportLabel } from "../../lib/sports.svelte";
  import { openActivity } from "../../layout/context";
  import { currentTheme } from "../../lib/appearance";
  import { bumpData, dataVersion, sportUnits, units } from "../../state/context";
  import { draggable, dropzone, type DragPayload } from "../../lib/drag";
  import { pickExportFolder } from "../../lib/dialog";
  import { askConfirm, notify } from "../../lib/ask";
  import { deleteEach, deleteQuestion } from "../../lib/deleting";
  import { isTextEntry } from "../../lib/keys";
  import ContextMenu from "../../app/ContextMenu.svelte";
  import DayPanel from "./DayPanel.svelte";
  import WorkoutLibrary from "../workouts/WorkoutLibrary.svelte";
  import PlannedEditor from "../workouts/PlannedEditor.svelte";
  import PlanAlerts from "./PlanAlerts.svelte";
  import { plannedChipText } from "../../lib/workouts";

  let { focus }: { focus: string | null } = $props();

  let mode = $state<Span>("1mo");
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
      "calendar-previous": () => (anchor = shiftSpan(anchor, mode, -1)),
      "calendar-next": () => (anchor = shiftSpan(anchor, mode, 1)),
      "calendar-today": () => (anchor = isoDate(new Date())),
      "calendar-mode": () => (mode = mode === "week" ? "1mo" : "week"),
    }),
  );

  const span = $derived(spanRange(anchor, mode, weekStart));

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
  const today = isoDate(new Date());

  /**
   * The month shade tinted with the text colour, which lightens in dark
   * themes and darkens in light ones, so the active month is the brightest.
   */
  const tinted = $derived($currentTheme.scheme === "dark" ? "active" : "other");

  /** Hours the week view offers as drop slots. */
  const HOURS = Array.from({ length: 18 }, (_, i) => i + 5);
  const hourOf = (time: string) => Math.min(HOURS[HOURS.length - 1], Math.max(HOURS[0], Number(time.slice(0, 2))));
  const hh = (h: number) => `${String(h).padStart(2, "0")}:00:00`;

  /**
   * Lands a drag on `date`: places a library workout, or moves (or with
   * `copy`, copies) a planned one. `time` undefined keeps a moved
   * workout's time.
   */
  /** What lands on a day: library workouts and planned ones. */
  const CALENDAR_DROPS: DragPayload["kind"][] = ["workout", "planned"];

  async function drop(payload: DragPayload, copy: boolean, date: string, time?: string | null) {
    try {
      if (payload.kind === "workout") {
        await api.plannedPlace(date, time ?? null, payload.id);
      } else if (payload.kind === "planned") {
        const p = view?.days.flatMap((d) => d.planned).find((x) => x.planned.id === payload.id);
        if (!p) return;
        const t = time === undefined ? (p.planned.time ?? null) : time;
        if (copy) await api.plannedCopy(payload.id, date, t);
        else await api.plannedUpdate({ ...p.planned, date, time: t });
      }
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Writes the shown range's planned workouts still to do as FIT files. */
  async function exportFit() {
    try {
      const target = await pickExportFolder("Choose a folder for the FIT workouts", "harrier-workouts.zip");
      if (!target) return;
      const from = span.from > today ? span.from : today;
      const paths = await api.plannedExportFit(from, span.to, target.path);
      if (paths.length) await target.finish();
      notify(paths.length ? `Saved ${paths.length} FIT workout${paths.length === 1 ? "" : "s"} to ${target.where}` : "No planned workouts to export.");
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Planned workouts picked with Shift- or Cmd-click, by id. */
  let picked = $state<number[]>([]);
  let menu = $state<{ x: number; y: number } | null>(null);
  const shownPlanned = $derived(view?.days.flatMap((d) => d.planned) ?? []);
  // Picks of workouts no longer shown (another range, deleted) lapse.
  const pickedPlanned = $derived(shownPlanned.filter((p) => p.planned.id != null && picked.includes(p.planned.id)));

  function clickPlanned(e: MouseEvent, p: PlannedView) {
    e.stopPropagation();
    const id = p.planned.id!;
    if (e.shiftKey || e.metaKey || e.ctrlKey) {
      picked = picked.includes(id) ? picked.filter((x) => x !== id) : [...picked, id];
      return;
    }
    picked = [];
    openPlanned = p;
  }

  /** Opens the menu for the picked workouts, or for this one alone when it is not among them. */
  function plannedMenu(e: MouseEvent, p: PlannedView) {
    e.preventDefault();
    e.stopPropagation();
    const id = p.planned.id!;
    if (!picked.includes(id)) picked = [id];
    menu = { x: e.clientX, y: e.clientY };
  }

  async function deletePicked() {
    menu = null;
    const doomed = pickedPlanned;
    if (doomed.length === 0) return;
    const question = deleteQuestion(
      doomed.map((p) => `${p.workout.name}, ${p.planned.date}`),
      { one: "planned workout", many: "planned workouts" },
    );
    if (!(await askConfirm(question, { action: "Delete", danger: true }))) return;
    const out = await deleteEach(doomed.map((p) => p.planned.id!), (id) => api.plannedDelete(id), errorMessage);
    picked = [];
    if (out.error) error = out.failed === doomed.length ? out.error : `${out.failed} of ${doomed.length} not deleted: ${out.error}`;
    else if (out.deleted.length > 1) notify(`Deleted ${out.deleted.length} planned workouts.`);
    bumpData();
  }

  /** Escape lets go of the picked workouts; Delete or Backspace deletes them. */
  function onKey(e: KeyboardEvent) {
    if (pickedPlanned.length === 0 || menu || e.defaultPrevented || isTextEntry(e.target)) return;
    if (e.key === "Escape") picked = [];
    else if (e.key === "Delete" || e.key === "Backspace") deletePicked();
    else return;
    e.preventDefault();
  }

  /** A sport's totals, or all sports' with a null sport; tonnage is always in strength's units. */
  function totalLine(t: SportTotal): string {
    const parts = [duration(t.duration_s)];
    if (t.distance_m > 0) parts.push(distance(t.distance_m, $sportUnits(t.sport)));
    if (t.load > 0) parts.push(`${Math.round(t.load)} load`);
    if (t.sets > 0) parts.push(`${t.sets} sets`);
    if (t.tonnage_kg > 0) parts.push(weight(t.tonnage_kg, $sportUnits(t.sport ?? "strength"), 0));
    return parts.join(" · ");
  }
</script>

{#snippet plannedChip(p: PlannedView)}
  <button
    class="planned"
    class:done={p.planned.activity_id != null}
    class:skipped={p.planned.status === "skipped"}
    class:missed={p.planned.date < today && p.planned.activity_id == null && p.planned.status !== "skipped"}
    style:border-color={SPORT_COLOURS[p.workout.sport]}
    style:color={SPORT_COLOURS[p.workout.sport]}
    class:picked={picked.includes(p.planned.id!)}
    title={`Planned: ${p.workout.name}${p.linked ? "" : " (edited for this day)"}${p.planned.notes ? ` — ${p.planned.notes}` : ""}. Drag to move, Alt-drag to copy; Shift-click to pick several, right-click to delete.`}
    use:draggable={{ kind: "planned", id: p.planned.id!, label: p.workout.name }}
    onclick={(e) => clickPlanned(e, p)}
    oncontextmenu={(e) => plannedMenu(e, p)}
  >
    {#if p.planned.time}{p.planned.time.slice(0, 5)} {/if}{plannedChipText(p)}{#if !p.linked && p.library} ✎{/if}
  </button>
{/snippet}

<div class="page">
<div class="calendar">
  <div class="row bar">
    <button onclick={() => (anchor = shiftSpan(anchor, mode, -1))}>‹</button>
    <button onclick={() => (anchor = isoDate(new Date()))}>Today</button>
    <button onclick={() => (anchor = shiftSpan(anchor, mode, 1))}>›</button>
    <h2 class="grow">{spanTitle(anchor, mode, weekStart)}</h2>
    <select bind:value={mode} title="Week views scroll a week at a time; swipe sideways over the calendar to scroll">
      {#each SPANS as s (s.span)}<option value={s.span}>{s.label}</option>{/each}
    </select>
    <button class:active={showLibrary} onclick={toggleLibrary} title="Show the workout library">Workouts</button>
    <button onclick={exportFit} title="Save the planned workouts still to do in this range as FIT files">Export FIT…</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <PlanAlerts to={span.to} />

  <div class="grid" class:week={mode === "week"} use:wheelScroll={(n) => (anchor = shiftSpan(anchor, mode, n))}>
    {#each weekdayNames(weekStart) as d (d)}<div class="head">{d}</div>{/each}
    <div class="head">Week</div>
    {#each weeks as w (w.total.start)}
      {#each w.days as day (day.date)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div
          class="day"
          class:other={!inSpan(day.date, anchor, mode)}
          class:tinted={monthShade(day.date, anchor, mode) === tinted}
          class:today={day.date === today}
          onclick={() => (openDay = day)}
          use:dropzone={{ accepts: CALENDAR_DROPS, ondrop: (pl, copy) => drop(pl, copy, day.date, mode === "week" ? null : undefined) }}
        >
          <div class="row top">
            <span class="num">{dayLabel(day.date, day.date === span.from)}</span>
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
              style:background={activitySportColour(a)}
              title={`${a.name} · ${activitySportLabel(a)}`}
              onclick={(e) => {
                e.stopPropagation();
                openActivity(a.id);
              }}
            >
              {duration(a.duration_s)}{a.load ? ` · ${Math.round(a.load)}` : ""}{a.is_test ? " · test" : ""}
            </button>
          {/each}
          {#if mode !== "week"}
            {#each day.planned as p (p.planned.id)}{@render plannedChip(p)}{/each}
          {:else}
            {#each day.planned.filter((p) => !p.planned.time) as p (p.planned.id)}{@render plannedChip(p)}{/each}
            <div class="slots">
              {#each HOURS as h (h)}
                <div class="slot" use:dropzone={{ accepts: CALENDAR_DROPS, ondrop: (pl, copy) => drop(pl, copy, day.date, hh(h)) }}>
                  <span class="hour">{h}</span>
                  {#each day.planned.filter((p) => p.planned.time && hourOf(p.planned.time) === h) as p (p.planned.id)}
                    {@render plannedChip(p)}
                  {/each}
                </div>
              {/each}
            </div>
          {/if}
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

<svelte:window onkeydown={onKey} />

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} onclose={() => (menu = null)} label="Planned workout actions">
    {#if pickedPlanned.length === 1}
      <button type="button" role="menuitem" onclick={() => { menu = null; openPlanned = pickedPlanned[0]; picked = []; }}>Open…</button>
    {:else}
      <button type="button" role="menuitem" onclick={() => { menu = null; picked = []; }}>Clear selection</button>
    {/if}
    <hr />
    <button type="button" role="menuitem" class="danger" disabled={pickedPlanned.length === 0} onclick={deletePicked}>
      {pickedPlanned.length > 1 ? `Delete ${pickedPlanned.length} planned workouts…` : "Delete planned workout…"}
    </button>
  </ContextMenu>
{/if}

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
  .day.tinted {
    background: color-mix(in srgb, var(--fg) 6%, var(--panel));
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
  .slots {
    display: flex;
    flex-direction: column;
    margin-top: 2px;
    border-top: 1px solid var(--border);
  }
  .slot {
    min-height: 16px;
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    align-items: center;
    border-bottom: 1px dotted var(--border);
  }
  .hour {
    width: 16px;
    color: var(--muted);
    font-size: calc(9px * var(--font-scale, 1));
  }
  .planned.done {
    border-style: solid;
    opacity: 0.6;
  }
  .planned.missed {
    outline: 1px solid var(--danger);
  }
  .planned.skipped {
    text-decoration: line-through;
    opacity: 0.5;
  }
  /* After `missed`, so a picked workout shows as picked. */
  .planned.picked {
    background: color-mix(in srgb, currentColor 16%, transparent);
    outline: 2px solid var(--accent);
    outline-offset: -1px;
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
