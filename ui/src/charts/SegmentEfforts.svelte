<script lang="ts">
  // Every effort on a segment, best first, with its activity, gap to the
  // anchor effort, speed, power, HR and VAM. Headers sort the table. The
  // filter (season or dates, HR and power ranges, fastest N), the ticks and
  // the anchor are shared with the other segment tiles through `choice`.
  import type { Readable, Writable } from "svelte/store";
  import type { Season, SegmentEffort } from "../api/bindings";
  import { chooseEfforts, effortColour, sortEfforts } from "../lib/efforts";
  import type { EffortChoice, EffortFilter, EffortSort } from "../lib/efforts";
  import { duration, signedDuration, speed } from "../lib/format";
  import type { ChartContext } from "./types";

  let {
    efforts,
    seasons,
    choice,
    ctx,
  }: { efforts: Readable<SegmentEffort[]>; seasons: Readable<Season[]>; choice: Writable<EffortChoice>; ctx: ChartContext } = $props();

  const COLUMNS: { key: EffortSort | null; label: string; num?: boolean; title?: string }[] = [
    { key: null, label: "" },
    { key: null, label: "⚓", title: "The anchor effort that time gaps are measured from" },
    { key: "time", label: "#", title: "Rank by time" },
    { key: "date", label: "Date" },
    { key: "activity", label: "Activity" },
    { key: "time", label: "Time", num: true },
    { key: "time", label: "Gap", num: true, title: "Time behind (+) or ahead of (−) the anchor" },
    { key: "speed", label: "Speed", num: true },
    { key: "power", label: "Power", num: true },
    { key: "hr", label: "HR", num: true },
    { key: "vam", label: "VAM", num: true },
  ];

  /** The column sorted by; several columns sort by time. */
  let sortColumn = $state(5);
  let descending = $state(false);

  const picked = $derived(chooseEfforts($efforts, $choice));
  const rows = $derived(sortEfforts(picked.shown, COLUMNS[sortColumn].key ?? "time", descending));
  const rankOf = $derived(new Map($efforts.map((e, i) => [e.id, i + 1])));
  const colourOf = (e: SegmentEffort) => effortColour(picked.shown.indexOf(e));
  const f = $derived($choice.filter);

  function sortBy(i: number) {
    const key = COLUMNS[i].key;
    if (!key) return;
    // A new column starts with what is usually wanted: fastest times and
    // names A–Z first, newest dates and highest values first otherwise.
    descending = i === sortColumn ? !descending : !["time", "activity"].includes(key);
    sortColumn = i;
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
  <div class="scroll">
    <table>
      <thead>
        <tr>
          {#each COLUMNS as c, i (i)}
            <th class:num={c.num} class:sortable={!!c.key} title={c.title} onclick={() => sortBy(i)}>
              {c.label}{#if i === sortColumn}<span class="arrow">{descending ? " ▼" : " ▲"}</span>{/if}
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
            <td>{rankOf.get(e.id)}{rankOf.get(e.id) === 1 ? " 🏆" : ""}</td>
            <td>{e.date}</td>
            <td>
              <a href="#top" onclick={(ev) => { ev.preventDefault(); ctx.openActivity(e.activity_id); }}>{e.activity_name ?? "Activity"}</a>
            </td>
            <td class="num">{duration(e.elapsed_s)}</td>
            <td class="num muted">{picked.anchor && picked.anchor !== e ? signedDuration(e.elapsed_s - picked.anchor.elapsed_s) : "–"}</td>
            <td class="num">{speed(e.avg_speed, ctx.units, ctx.segment?.sport)}</td>
            <td class="num">{e.avg_power ? `${Math.round(e.avg_power)} W` : "–"}</td>
            <td class="num">{e.avg_hr ? Math.round(e.avg_hr) : "–"}</td>
            <td class="num">{e.vam ? Math.round(e.vam) : "–"}</td>
          </tr>
        {:else}
          <tr>
            <td colspan={COLUMNS.length} class="muted">
              {$efforts.length ? "No efforts match the filter." : "No efforts yet; matching runs in the background."}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</div>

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
