<script lang="ts">
  // Interactive Gantt timeline modal for seasons, blocks and phases:
  // shows hierarchy, sibling overlaps, overlaid race/test events, and lets users
  // reorder, reparent, create or edit items while seeing the timeline update live.
  import * as d3 from "d3";
  import type { Event, Season } from "../../api/bindings";
  import { escapeClose } from "../../lib/escape";
  import { isoDate, parseDate } from "../../lib/format";
  import { flattenSeasonTree } from "../../lib/seasons";

  let {
    seasons,
    events,
    reversed = false,
    ontogglereverse,
    onclose,
    onselect,
    onedit,
    onnewchild,
    onnewroot,
    onmove,
  }: {
    seasons: Season[];
    events: Event[];
    reversed?: boolean;
    ontogglereverse?: () => void;
    onclose: () => void;
    onselect: (s: Season) => void;
    onedit: (s: Season) => void;
    onnewchild: (parent: Season) => void;
    onnewroot: () => void;
    onmove: (seasonId: number, delta: -1 | 1) => void;
  } = $props();

  const rows = $derived(flattenSeasonTree(seasons, { reverse: reversed }));
  const overlapCount = $derived(rows.filter((r) => r.overlaps.length > 0).length);

  // Timeline horizontal bounds across all seasons (and events within ±30d).
  const bounds = $derived.by(() => {
    const dates: Date[] = [];
    for (const s of seasons) {
      dates.push(parseDate(s.start_date), parseDate(s.end_date));
    }
    if (dates.length === 0) {
      const now = new Date();
      return [
        new Date(now.getFullYear(), 0, 1),
        new Date(now.getFullYear(), 11, 31),
      ] as [Date, Date];
    }
    let [lo, hi] = d3.extent(dates) as [Date, Date];
    const spanMs = Math.max(86_400_000 * 30, hi.getTime() - lo.getTime());
    const padMs = spanMs * 0.04;
    return [new Date(lo.getTime() - padMs), new Date(hi.getTime() + padMs)] as [Date, Date];
  });

  const timelineWidth = 760;
  const xScale = $derived(d3.scaleTime().domain(bounds).range([0, timelineWidth]));
  const ticks = $derived(xScale.ticks(8));
  const todayDate = parseDate(isoDate(new Date()));
  const todayX = $derived(xScale(todayDate));
  const visibleEvents = $derived(
    events.filter((e) => {
      const d = parseDate(e.date);
      return d >= bounds[0] && d <= bounds[1];
    }),
  );

  function barRect(start: string, end: string): { x: number; w: number } {
    const x0 = xScale(parseDate(start));
    const x1 = xScale(parseDate(end));
    return { x: x0, w: Math.max(6, x1 - x0) };
  }

  function formatTick(d: Date): string {
    if (d.getMonth() === 0 && d.getDate() === 1) return String(d.getFullYear());
    return d.toLocaleDateString(undefined, { month: "short", year: "numeric" });
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal gantt-modal">
    <div class="row header">
      <div class="grow">
        <h3>Seasons, blocks &amp; phases timeline</h3>
        <p class="muted">
          Click a bar to view it in Overview · Use ↑/↓ to reorder siblings ·
          {#if overlapCount > 0}
            <span class="warn-text">{overlapCount} item(s) have sibling date overlaps (hatched).</span>
          {:else}
            No sibling overlaps detected.
          {/if}
        </p>
      </div>
      {#if ontogglereverse}
        <button
          class:active-btn={reversed}
          aria-pressed={reversed}
          onclick={ontogglereverse}
          title={reversed
            ? "Season order reversed (most recent at top) — click to restore original order"
            : "Reverse season order (show most recent at top)"}
        >
          {reversed ? "↓↑ Reversed" : "↑↓ Reverse order"}
        </button>
      {/if}
      <button onclick={onnewroot}>＋ New season</button>
      <button onclick={onclose}>Close</button>
    </div>

    {#if rows.length === 0}
      <p class="muted empty">No seasons, blocks, or phases yet. Click <b>＋ New season</b> to create one.</p>
    {:else}
      <div class="gantt-scroll">
        <div class="gantt-grid">
          <div class="col-label head-cell">Hierarchy</div>
          <div class="col-timeline head-cell">
            <svg width={timelineWidth} height="28" class="axis-svg">
              {#each ticks as t (t.getTime())}
                {@const tx = xScale(t)}
                <line x1={tx} x2={tx} y1="18" y2="28" stroke="var(--border)" />
                <text x={tx + 3} y="14" font-size="11" fill="var(--muted)">{formatTick(t)}</text>
              {/each}
            </svg>
          </div>

          {#each rows as row (row.season.id ?? row.season.name)}
            {@const s = row.season}
            {@const rect = barRect(s.start_date, s.end_date)}
            <div class="col-label row-cell" style:padding-left="{8 + row.depth * 16}px">
              <span class="swatch" style:background={s.colour}></span>
              <div class="label-text grow">
                <div class="name-line">
                  <button
                    class="link-btn"
                    onclick={() => {
                      onselect(s);
                      onclose();
                    }}
                    title="Select in Overview"
                  >
                    {s.name}
                  </button>
                  <span class="kind-pill">{s.kind}</span>
                  {#if row.overlaps.length > 0}
                    <span
                      class="overlap-badge"
                      title={row.overlaps.map((o) => `Overlaps ${o.withName} (${o.days}d: ${o.from}–${o.to})`).join("\n")}
                    >
                      overlap
                    </span>
                  {/if}
                </div>
                <div class="dates-sub muted">{s.start_date} – {s.end_date}</div>
              </div>
              <div class="row-actions">
                <button
                  class="mini"
                  disabled={row.siblingIndex === 0}
                  onclick={() => s.id !== null && onmove(s.id, -1)}
                  title="Move up"
                >
                  ↑
                </button>
                <button
                  class="mini"
                  disabled={row.siblingIndex >= row.siblingCount - 1}
                  onclick={() => s.id !== null && onmove(s.id, 1)}
                  title="Move down"
                >
                  ↓
                </button>
                <button class="mini" onclick={() => onnewchild(s)} title="Add child block/phase">＋</button>
                <button class="mini" onclick={() => onedit(s)} title="Edit">✎</button>
              </div>
            </div>

            <div class="col-timeline row-cell">
              <svg width={timelineWidth} height="34" class="bar-svg">
                <defs>
                  <pattern
                    id={`ov-hatch-${s.id ?? 0}`}
                    width="6"
                    height="6"
                    patternUnits="userSpaceOnUse"
                    patternTransform="rotate(45)"
                  >
                    <line x1="0" y1="0" x2="0" y2="6" stroke="#e15759" stroke-width="2" stroke-opacity="0.85" />
                  </pattern>
                </defs>

                {#each ticks as t (t.getTime())}
                  {@const tx = xScale(t)}
                  <line x1={tx} x2={tx} y1="0" y2="34" stroke="var(--grid, rgba(128,128,128,0.18))" />
                {/each}

                {#if todayX >= 0 && todayX <= timelineWidth}
                  <line
                    x1={todayX}
                    x2={todayX}
                    y1="0"
                    y2="34"
                    stroke="var(--accent)"
                    stroke-dasharray="3 2"
                    stroke-opacity="0.7"
                  />
                {/if}

                {#each visibleEvents as ev (ev.id ?? ev.date + ev.name)}
                  {@const ex = xScale(parseDate(ev.date))}
                  <line
                    x1={ex}
                    x2={ex}
                    y1="0"
                    y2="34"
                    stroke={ev.priority === "A" ? "var(--danger)" : "var(--muted)"}
                    stroke-opacity="0.35"
                    stroke-dasharray="2 2"
                  />
                {/each}

                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <g
                  class="gantt-bar"
                  onclick={() => {
                    onselect(s);
                    onclose();
                  }}
                >
                  <rect
                    x={rect.x}
                    y={row.depth === 0 ? 5 : 7}
                    width={rect.w}
                    height={row.depth === 0 ? 24 : 20}
                    rx="4"
                    fill={s.colour}
                    fill-opacity={row.depth === 0 ? 0.32 : 0.8}
                    stroke={s.colour}
                    stroke-width={row.depth === 0 ? 1.8 : 1}
                  />
                  {#if rect.w >= 46}
                    <text
                      x={rect.x + 6}
                      y="21"
                      font-size="11"
                      font-weight={row.depth === 0 ? "600" : "500"}
                      fill="var(--fg)"
                    >
                      {s.name}
                    </text>
                  {/if}
                  <title>{s.name} ({s.kind}): {s.start_date} – {s.end_date}</title>
                </g>

                {#each row.overlaps as ov (ov.withName + ov.from)}
                  {@const oRect = barRect(ov.from, ov.to)}
                  <rect
                    x={oRect.x}
                    y={row.depth === 0 ? 5 : 7}
                    width={oRect.w}
                    height={row.depth === 0 ? 24 : 20}
                    rx="3"
                    fill={`url(#ov-hatch-${s.id ?? 0})`}
                    stroke="#e15759"
                    stroke-width="1"
                  >
                    <title>Overlap with {ov.withName}: {ov.from} – {ov.to} ({ov.days}d)</title>
                  </rect>
                {/each}
              </svg>
            </div>
          {/each}

          {#if visibleEvents.length > 0}
            <div class="col-label row-cell muted">Events</div>
            <div class="col-timeline row-cell">
              <svg width={timelineWidth} height="28" class="bar-svg">
                {#each visibleEvents as ev (ev.id ?? ev.date + ev.name)}
                  {@const ex = xScale(parseDate(ev.date))}
                  <g transform={`translate(${ex}, 14)`}>
                    <polygon
                      points="0,-5 5,0 0,5 -5,0"
                      fill={ev.priority === "A" ? "var(--danger)" : "var(--accent)"}
                    />
                    <title>{ev.name} ({ev.date} · {ev.kind}{ev.priority ? ` · ${ev.priority}` : ""})</title>
                  </g>
                {/each}
              </svg>
            </div>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .gantt-modal {
    width: min(1160px, 95vw);
    max-width: 95vw;
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .header {
    gap: 8px;
    align-items: flex-start;
  }
  .header h3 {
    margin: 0 0 2px;
  }
  .header p {
    margin: 0;
    font-size: 12px;
  }
  .warn-text {
    color: var(--danger);
    font-weight: 600;
  }
  .empty {
    padding: 20px 0;
  }
  .gantt-scroll {
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .gantt-grid {
    display: grid;
    grid-template-columns: minmax(290px, 340px) 760px;
    align-items: stretch;
  }
  .head-cell {
    font-weight: 600;
    font-size: 12px;
    border-bottom: 1px solid var(--border);
    padding: 6px 8px;
    background: var(--bg);
    position: sticky;
    top: 0;
    z-index: 2;
  }
  .row-cell {
    border-bottom: 1px solid var(--border);
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 36px;
  }
  .col-label {
    border-right: 1px solid var(--border);
    padding-right: 6px;
  }
  .col-timeline {
    padding: 0;
    overflow: hidden;
  }
  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 2px;
    flex: none;
  }
  .label-text {
    min-width: 0;
  }
  .name-line {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .link-btn {
    border: none;
    background: none;
    padding: 0;
    color: inherit;
    font-weight: 600;
    cursor: pointer;
    text-align: left;
  }
  .link-btn:hover {
    text-decoration: underline;
  }
  .kind-pill {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid var(--border);
    color: var(--muted);
  }
  .overlap-badge {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(225, 87, 89, 0.16);
    color: #e15759;
    font-weight: 600;
  }
  .dates-sub {
    font-size: 11px;
  }
  .row-actions {
    display: flex;
    gap: 2px;
    flex: none;
  }
  .mini {
    padding: 1px 5px;
    font-size: 11px;
  }
  .axis-svg,
  .bar-svg {
    display: block;
  }
  .gantt-bar {
    cursor: pointer;
  }
  .active-btn {
    border-color: var(--accent);
    background: var(--selection);
    font-weight: 600;
  }
</style>
