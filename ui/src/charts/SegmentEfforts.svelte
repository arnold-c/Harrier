<script lang="ts">
  // Every effort on a segment, best first, with its activity, gap to the
  // best, speed, power, HR and VAM. The date and fastest-N filter and the
  // ticks are shared with the other segment tiles through `choice`.
  import type { Readable, Writable } from "svelte/store";
  import type { SegmentEffort } from "../api/bindings";
  import { chooseEfforts, effortColour } from "../lib/efforts";
  import type { EffortChoice } from "../lib/efforts";
  import { duration, speed } from "../lib/format";
  import type { ChartContext } from "./types";

  let { efforts, choice, ctx }: { efforts: Readable<SegmentEffort[]>; choice: Writable<EffortChoice>; ctx: ChartContext } = $props();

  const picked = $derived(chooseEfforts($efforts, $choice));
  const best = $derived($efforts.length ? Math.min(...$efforts.map((e) => e.elapsed_s)) : null);
  const rankOf = $derived(new Map($efforts.map((e, i) => [e.id, i + 1])));

  function setFilter(key: "from" | "to" | "top", value: string) {
    const v = key === "top" ? (value ? Math.max(1, Math.round(Number(value))) : null) : value || null;
    choice.update((c) => ({ ...c, filter: { ...c.filter, [key]: v } }));
  }

  function toggle(e: SegmentEffort) {
    const id = e.id ?? -1;
    choice.update((c) => ({ ...c, dropped: c.dropped.includes(id) ? c.dropped.filter((d) => d !== id) : [...c.dropped, id] }));
  }

  function tickAll(on: boolean) {
    choice.update((c) => ({ ...c, dropped: on ? [] : picked.shown.map((e) => e.id ?? -1) }));
  }
</script>

<div class="efforts-tile">
  <div class="row bar">
    <span class="muted grow">{picked.shown.length} of {$efforts.length} shown, {picked.ticked.length} ticked</span>
    <label>From <input type="date" value={$choice.filter.from ?? ""} onchange={(e) => setFilter("from", e.currentTarget.value)} /></label>
    <label>To <input type="date" value={$choice.filter.to ?? ""} onchange={(e) => setFilter("to", e.currentTarget.value)} /></label>
    <label>
      Fastest
      <input type="number" min="1" placeholder="all" value={$choice.filter.top ?? ""} onchange={(e) => setFilter("top", e.currentTarget.value)} />
    </label>
    <button onclick={() => tickAll(true)}>Tick all</button>
    <button onclick={() => tickAll(false)}>Untick all</button>
  </div>
  <div class="scroll">
    <table>
      <thead>
        <tr>
          <th></th><th>#</th><th>Date</th><th>Activity</th><th class="num">Time</th><th class="num">Gap</th><th class="num">Speed</th>
          <th class="num">Power</th><th class="num">HR</th><th class="num">VAM</th>
        </tr>
      </thead>
      <tbody>
        {#each picked.shown as e, i (e.id)}
          <tr>
            <td class="tick">
              <input type="checkbox" checked={!$choice.dropped.includes(e.id ?? -1)} onchange={() => toggle(e)} title="Show in the overlay" />
              <span class="swatch" style:background={effortColour(i)}></span>
            </td>
            <td>{rankOf.get(e.id)}{e.elapsed_s === best ? " 🏆" : ""}</td>
            <td>{e.date}</td>
            <td>
              <a href="#top" onclick={(ev) => { ev.preventDefault(); ctx.openActivity(e.activity_id); }}>{e.activity_name ?? "Activity"}</a>
            </td>
            <td class="num">{duration(e.elapsed_s)}</td>
            <td class="num muted">{best !== null && e.elapsed_s > best ? `+${duration(e.elapsed_s - best)}` : "–"}</td>
            <td class="num">{speed(e.avg_speed, ctx.units, ctx.segment?.sport)}</td>
            <td class="num">{e.avg_power ? `${Math.round(e.avg_power)} W` : "–"}</td>
            <td class="num">{e.avg_hr ? Math.round(e.avg_hr) : "–"}</td>
            <td class="num">{e.vam ? Math.round(e.vam) : "–"}</td>
          </tr>
        {:else}
          <tr>
            <td colspan="10" class="muted">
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
    flex-wrap: wrap;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  .bar input[type="number"] {
    width: 5em;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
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
