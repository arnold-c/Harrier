<script lang="ts">
  // A plan's calendar, two weeks or a month at a time: the adaptive plan's
  // days, or the workouts a manual plan lays out while it is edited.
  // Entries are chips coloured by sport; dashed ones are suggestions.
  import { onMount, type Snippet } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { WeekStart } from "../../lib/calendar";
  import { SPORT_COLOURS, isoDate, parseDate } from "../../lib/format";
  import {
    PLAN_SPANS,
    byDate,
    daysBetween,
    shiftSpan,
    spanRange,
    spanTitle,
    type CalendarEntry,
    type PlanSpan,
  } from "../../lib/plan-calendar";

  let {
    entries,
    marks = [],
    span = $bindable("2w"),
    anchor = $bindable(),
    home,
    homeLabel = "Today",
    selected = null,
    onselect,
    actions,
  }: {
    entries: CalendarEntry[];
    /** Events and goals, shown as lines on their days. */
    marks?: { date: string; text: string; strong?: boolean }[];
    span?: PlanSpan;
    anchor: string;
    /** Where the home button goes. */
    home: string;
    homeLabel?: string;
    /** The selected entry's key. */
    selected?: string | null;
    onselect?: (e: CalendarEntry) => void;
    actions?: Snippet;
  } = $props();

  let weekStart = $state<WeekStart>("mon");
  onMount(() => {
    if (inTauri()) api.settingsGet("week_start").then((v) => (v === "sun" || v === "sat" || v === "mon") && (weekStart = v));
  });

  const range = $derived(spanRange(anchor, span, weekStart));
  const days = $derived(daysBetween(range.from, range.to));
  const byDay = $derived(byDate(entries));
  const marksByDay = $derived(byDate(marks));
  const heads = $derived(days.slice(0, 7).map((d) => parseDate(d).toLocaleDateString(undefined, { weekday: "short" })));
  const month = $derived(parseDate(anchor).getMonth());
  const today = isoDate(new Date());

  /** The day's number, with its month on the first day shown and the 1st. */
  function dayLabel(date: string, i: number): string {
    const d = parseDate(date);
    return i === 0 || d.getDate() === 1 ? d.toLocaleDateString(undefined, { day: "numeric", month: "short" }) : String(d.getDate());
  }
</script>

<section class="plan-calendar">
  <div class="row bar">
    <button onclick={() => (anchor = shiftSpan(anchor, span, -1))} title="Earlier">‹</button>
    <button onclick={() => (anchor = home)}>{homeLabel}</button>
    <button onclick={() => (anchor = shiftSpan(anchor, span, 1))} title="Later">›</button>
    <h3 class="grow">{spanTitle(anchor, span, weekStart)}</h3>
    {@render actions?.()}
    <span class="spans">
      {#each PLAN_SPANS as s (s.span)}
        <button class:active={span === s.span} onclick={() => (span = s.span)}>{s.label}</button>
      {/each}
    </span>
  </div>

  <div class="grid" class:month={span === "1mo"}>
    {#each heads as h, i (i)}<div class="head">{h}</div>{/each}
    {#each days as date, i (date)}
      <div class="day" class:today={date === today} class:other={span === "1mo" && parseDate(date).getMonth() !== month}>
        <div class="num">{dayLabel(date, i)}</div>
        {#each marksByDay.get(date) ?? [] as m, j (j)}
          <div class="mark" class:strong={m.strong}>{m.text}</div>
        {/each}
        {#each byDay.get(date) ?? [] as e (e.key)}
          <button
            class="entry"
            class:dashed={e.dashed}
            class:selected={selected === e.key}
            style:--sport-colour={e.sport ? SPORT_COLOURS[e.sport] : "#8d99ae"}
            title={e.title ?? e.label}
            onclick={() => onselect?.(e)}
          >
            <span class="label">{e.label}</span>
            {#if e.sub}<span class="sub">{e.sub}</span>{/if}
            {#if e.detail || e.tags?.length}
              <span class="foot">
                <span>{e.detail ?? ""}</span>
                <span class="tags">
                  {#each e.tags ?? [] as t (t.text)}<span class="tag {t.kind}">{t.text}</span>{/each}
                </span>
              </span>
            {/if}
          </button>
        {/each}
      </div>
    {/each}
  </div>
</section>

<style>
  .plan-calendar {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  h3 {
    margin: 0;
    font-size: calc(15px * var(--font-scale, 1));
  }
  .spans button {
    border-color: transparent;
  }
  .spans button.active {
    border-color: var(--border);
    background: var(--panel);
    font-weight: 600;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 4px;
  }
  .head {
    color: var(--muted);
    font-size: calc(11px * var(--font-scale, 1));
    padding: 0 4px;
  }
  .day {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    min-height: 96px;
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .grid.month .day {
    min-height: 72px;
  }
  .day.today {
    border-color: var(--accent);
  }
  .day.other {
    opacity: 0.5;
  }
  .num {
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--muted);
    font-weight: 600;
  }
  .mark {
    font-size: calc(11px * var(--font-scale, 1));
    border-left: 3px solid var(--muted);
    padding-left: 3px;
  }
  .mark.strong {
    border-color: var(--danger, #c62828);
    font-weight: 600;
  }
  .entry {
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 3px 5px;
    border-radius: 4px;
    border: 1px solid var(--border);
    border-left: 4px solid var(--sport-colour);
    background: var(--bg);
    cursor: pointer;
    min-width: 0;
  }
  .entry.dashed {
    border-style: dashed;
    border-left-style: solid;
  }
  .entry.selected {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .label {
    font-weight: 600;
    font-size: calc(12px * var(--font-scale, 1));
    line-height: 1.25;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grid.month .label {
    white-space: nowrap;
  }
  .sub,
  .foot {
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--muted);
  }
  .foot {
    display: flex;
    justify-content: space-between;
    gap: 4px;
  }
  .tags {
    display: flex;
    gap: 3px;
  }
  .tag {
    font-size: calc(9px * var(--font-scale, 1));
    font-weight: 600;
    padding: 0 3px;
    border-radius: 3px;
  }
  .tag.test {
    background: #e15759;
    color: #fff;
  }
  .tag.goal {
    background: #59a14f;
    color: #fff;
  }
  .tag.pin {
    background: rgba(78, 121, 167, 0.18);
    color: #4e79a7;
  }
</style>
