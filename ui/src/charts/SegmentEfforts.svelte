<script lang="ts">
  // Every effort on a segment, best first, with the columns chosen in the
  // tile's settings or by right-clicking the table: its rank, activity,
  // gap to the anchor effort, speed, power, HR, VAM and more. Headers sort
  // the table. The filter (season or dates, HR and power ranges, fastest
  // N), the ticks and the anchor are shared with the other segment tiles
  // through `choice`.
  import type { Readable, Writable } from "svelte/store";
  import type { Season, SegmentEffort } from "../api/bindings";
  import ContextMenu from "../app/ContextMenu.svelte";
  import { DEFAULT_EFFORT_COLUMNS, EFFORT_COLUMNS, EFFORT_COLUMN_TITLES, chooseEfforts, effortColour, powerPerBeat, sortEfforts, withColumn } from "../lib/efforts";
  import type { EffortChoice, EffortColumn, EffortFilter, EffortSort } from "../lib/efforts";
  import { duration, signedDuration, speed } from "../lib/format";
  import type { ChartContext } from "./types";

  let {
    efforts,
    seasons,
    columns,
    onColumns,
    choice,
    ctx,
  }: {
    efforts: Readable<SegmentEffort[]>;
    seasons: Readable<Season[]>;
    columns: Readable<EffortColumn[]>;
    onColumns: (columns: EffortColumn[]) => void;
    choice: Writable<EffortChoice>;
    ctx: ChartContext;
  } = $props();

  /** Each column's header, what it sorts by, and whether it holds numbers. */
  const COLUMN: Record<EffortColumn, { sort: EffortSort; label: string; num?: boolean; title?: string }> = {
    rank: { sort: "time", label: "#", title: "Rank by time" },
    date: { sort: "date", label: "Date" },
    activity: { sort: "activity", label: "Activity" },
    time: { sort: "time", label: "Time", num: true },
    gap: { sort: "time", label: "Gap", num: true, title: "Time behind (+) or ahead of (−) the anchor" },
    speed: { sort: "speed", label: "Speed", num: true },
    power: { sort: "power", label: "Power", num: true },
    hr: { sort: "hr", label: "HR", num: true },
    power_hr: { sort: "power_hr", label: "W/bpm", num: true, title: "Average power per beat of average heart rate" },
    vam: { sort: "vam", label: "VAM", num: true, title: "Vertical ascent rate, m/h" },
    start: { sort: "start", label: "Starts", num: true, title: "How far into the activity the effort starts" },
  };

  /** The column sorted by; it stays sorted by even when hidden. */
  let sortColumn = $state<EffortColumn>("time");
  let descending = $state(false);
  let menu = $state<{ x: number; y: number } | null>(null);

  const picked = $derived(chooseEfforts($efforts, $choice));
  const rows = $derived(sortEfforts(picked.shown, COLUMN[sortColumn].sort, descending));
  const rankOf = $derived(new Map($efforts.map((e, i) => [e.id, i + 1])));
  const colourOf = (e: SegmentEffort) => effortColour(picked.shown.indexOf(e));
  const f = $derived($choice.filter);

  function sortBy(c: EffortColumn) {
    const key = COLUMN[c].sort;
    // A new column starts with what is usually wanted: fastest times,
    // names A–Z and earliest starts first, newest dates and highest values
    // first otherwise.
    descending = c === sortColumn ? !descending : !["time", "activity", "start"].includes(key);
    sortColumn = c;
  }

  function openMenu(e: MouseEvent) {
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY };
  }

  function setFilter(patch: Partial<EffortFilter>) {
    choice.update((c) => ({ ...c, filter: { ...c.filter, ...patch } }));
  }

  const num = (v: string) => (v.trim() === "" ? null : Number(v));

  function setDate(key: "from" | "to", v: string) {
    setFilter({ [key]: v || null, season: null });
  }

  function setSeason(v: string) {
    const s = $seasons.find((x) => String(x.id) === v);
    setFilter(s ? { season: s.id, from: s.start_date, to: s.end_date } : { season: null, from: null, to: null });
  }

  function toggle(e: SegmentEffort) {
    const id = e.id ?? -1;
    choice.update((c) => ({ ...c, dropped: c.dropped.includes(id) ? c.dropped.filter((d) => d !== id) : [...c.dropped, id] }));
  }

  function tickAll(on: boolean) {
    choice.update((c) => ({ ...c, dropped: on ? [] : picked.shown.map((e) => e.id ?? -1) }));
  }

  const setAnchor = (e: SegmentEffort) => choice.update((c) => ({ ...c, anchor: e.id }));
</script>

<div class="efforts-tile">
  <div class="bar">
    <div class="row">
      <label>
        Season
        <select value={f.season != null ? String(f.season) : ""} onchange={(e) => setSeason(e.currentTarget.value)}>
          <option value="">Any / dates</option>
          {#each $seasons as s (s.id)}<option value={String(s.id)}>{s.name}</option>{/each}
        </select>
      </label>
      <label>From <input type="date" value={f.from ?? ""} onchange={(e) => setDate("from", e.currentTarget.value)} /></label>
      <label>To <input type="date" value={f.to ?? ""} onchange={(e) => setDate("to", e.currentTarget.value)} /></label>
      <label>
        Fastest
        <input class="n" type="number" min="1" placeholder="all" value={f.top ?? ""} onchange={(e) => setFilter({ top: num(e.currentTarget.value) })} />
      </label>
    </div>
    <div class="row">
      <label>
        HR
        <input class="n" type="number" placeholder="min" value={f.minHr ?? ""} onchange={(e) => setFilter({ minHr: num(e.currentTarget.value) })} />–<input
          class="n"
          type="number"
          placeholder="max"
          value={f.maxHr ?? ""}
          onchange={(e) => setFilter({ maxHr: num(e.currentTarget.value) })}
        />
      </label>
      <label>
        Power
        <input class="n" type="number" placeholder="min" value={f.minPower ?? ""} onchange={(e) => setFilter({ minPower: num(e.currentTarget.value) })} />–<input
          class="n"
          type="number"
          placeholder="max"
          value={f.maxPower ?? ""}
          onchange={(e) => setFilter({ maxPower: num(e.currentTarget.value) })}
        />
        W
      </label>
      <span class="grow"></span>
      <span class="muted">{picked.shown.length} of {$efforts.length} shown, {picked.ticked.length} ticked</span>
      <button onclick={() => tickAll(true)}>Tick all</button>
      <button onclick={() => tickAll(false)}>Untick all</button>
    </div>
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="scroll" oncontextmenu={openMenu}>
    <table>
      <thead>
        <tr title="Right-click to choose the columns">
          <th></th>
          <th title="The anchor effort that time gaps are measured from">⚓</th>
          {#each $columns as c (c)}
            <th class:num={COLUMN[c].num} class="sortable" title={COLUMN[c].title} onclick={() => sortBy(c)}>
              {COLUMN[c].label}{#if c === sortColumn}<span class="arrow">{descending ? " ▼" : " ▲"}</span>{/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each rows as e (e.id)}
          <tr class:anchor={picked.anchor === e}>
            <td class="tick">
              <input type="checkbox" checked={!$choice.dropped.includes(e.id ?? -1)} onchange={() => toggle(e)} title="Show in the overlay and replay" />
              <span class="swatch" style:background={colourOf(e)}></span>
            </td>
            <td><input type="radio" checked={picked.anchor === e} onchange={() => setAnchor(e)} title="Measure time gaps from this effort" /></td>
            {#each $columns as c (c)}{@render cell(c, e)}{/each}
          </tr>
        {:else}
          <tr>
            <td colspan={$columns.length + 2} class="muted">
              {$efforts.length ? "No efforts match the filter." : "No efforts yet; matching runs in the background."}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</div>

{#snippet cell(c: EffortColumn, e: SegmentEffort)}
  {#if c === "rank"}
    <td>{rankOf.get(e.id)}{rankOf.get(e.id) === 1 ? " 🏆" : ""}</td>
  {:else if c === "date"}
    <td>{e.date}</td>
  {:else if c === "activity"}
    <td>
      <a href="#top" onclick={(ev) => { ev.preventDefault(); ctx.openActivity(e.activity_id); }}>{e.activity_name ?? "Activity"}</a>
    </td>
  {:else if c === "time"}
    <td class="num">{duration(e.elapsed_s)}</td>
  {:else if c === "gap"}
    <td class="num muted">{picked.anchor && picked.anchor !== e ? signedDuration(e.elapsed_s - picked.anchor.elapsed_s) : "–"}</td>
  {:else if c === "speed"}
    <td class="num">{speed(e.avg_speed, ctx.units, ctx.segment?.sport)}</td>
  {:else if c === "power"}
    <td class="num">{e.avg_power ? `${Math.round(e.avg_power)} W` : "–"}</td>
  {:else if c === "hr"}
    <td class="num">{e.avg_hr ? Math.round(e.avg_hr) : "–"}</td>
  {:else if c === "power_hr"}
    <td class="num">{powerPerBeat(e)?.toFixed(2) ?? "–"}</td>
  {:else if c === "vam"}
    <td class="num">{e.vam ? Math.round(e.vam) : "–"}</td>
  {:else}
    <td class="num">{duration(e.start_s)}</td>
  {/if}
{/snippet}

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} onclose={() => (menu = null)} label="Columns">
    {#each EFFORT_COLUMNS as c (c)}
      <label role="menuitem">
        <input type="checkbox" checked={$columns.includes(c)} onchange={(e) => onColumns(withColumn($columns, c, e.currentTarget.checked))} />
        {EFFORT_COLUMN_TITLES[c]}
      </label>
    {/each}
    <hr />
    <button type="button" role="menuitem" onclick={() => { menu = null; onColumns([...DEFAULT_EFFORT_COLUMNS]); }}>Default columns</button>
  </ContextMenu>
{/if}

<style>
  .efforts-tile {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  .bar .row {
    flex-wrap: wrap;
  }
  .n {
    width: 4.5em;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  th.sortable {
    cursor: pointer;
    user-select: none;
  }
  .arrow {
    color: var(--muted);
  }
  tr.anchor {
    background: var(--selection);
  }
  .tick {
    white-space: nowrap;
  }
  .swatch {
    display: inline-block;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    vertical-align: middle;
  }
</style>
