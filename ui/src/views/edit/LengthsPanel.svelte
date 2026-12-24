<script lang="ts">
  // A pool swim's lengths as the watch counted them, for the data editor:
  // each length's time, pace, stroke and strokes, the ones that look
  // miscounted marked, and buttons to split a length (a missed turn),
  // merge it with the next (a turn counted that was not), make it a rest
  // or swum, and set the pool's length. Each change goes to the editor's
  // draft, whose speed, distance and stroke rate follow the lengths.
  import type { EditOp, LengthFlag, PoolSwimView } from "../../api/client";
  import { duration } from "../../lib/format";
  import type { Units } from "../../lib/format";
  import { lengthFlagText, lengthPace } from "../../lib/data-edit";

  let {
    view,
    units,
    busy,
    onop,
    onpick,
  }: {
    view: PoolSwimView;
    units: Units;
    busy: boolean;
    /** Sends a change to the draft. */
    onop: (op: EditOp) => void;
    /** A length was clicked: its seconds, to show on the charts. */
    onpick: (start: number, end: number) => void;
  } = $props();

  const flags = $derived(new Map<number, LengthFlag>(view.flags.map((f) => [f.index, f])));
  const swum = $derived(view.swim.lengths.filter((l) => l.active).length);
  const metres = $derived(view.swim.pool_m ? swum * view.swim.pool_m : null);
  const per = $derived(units === "imperial" ? "100 yd" : "100 m");
  let picked = $state<number | null>(null);

  function setPool(e: Event) {
    const v = Number((e.target as HTMLInputElement).value);
    if (Number.isFinite(v) && v > 0 && v !== view.swim.pool_m) onop({ op: "pool_length", metres: v });
  }

  function pick(i: number) {
    picked = i;
    const l = view.swim.lengths[i];
    onpick(Math.floor(l.start_s), Math.ceil(l.start_s + l.duration_s));
  }
</script>

<section class="lengths">
  <div class="row head">
    <label>
      Pool
      <input class="num" type="number" min="10" max="100" step="0.5" value={view.swim.pool_m ?? ""} placeholder="?" disabled={busy} onchange={setPool} />
      m
    </label>
    <span class="muted">
      {swum} lengths{#if metres !== null} · {metres} m{/if}
      {#if view.flags.length} · <strong class="warn">{view.flags.length} look miscounted</strong>{/if}
      {#if view.edited} · edited{/if}
    </span>
  </div>
  <div class="table">
    <table>
      <thead>
        <tr>
          <th>#</th>
          <th>Start</th>
          <th>Time</th>
          <th>/{per}</th>
          <th>Stroke</th>
          <th>Strokes</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each view.swim.lengths as l, i (i)}
          {@const flag = flags.get(i)}
          {@const pace = lengthPace(l, view.swim.pool_m, units)}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
          <tr class:rest={!l.active} class:flagged={flag !== undefined} class:picked={picked === i} title={flag ? lengthFlagText(flag) : undefined} onclick={() => pick(i)}>
            <td>{i + 1}</td>
            <td>{duration(l.start_s)}</td>
            <td>{l.duration_s.toFixed(1)} s</td>
            <td>{pace === null ? "" : duration(pace)}</td>
            <td>{l.active ? (l.stroke ?? "") : "rest"}</td>
            <td>{l.active && l.strokes != null ? Math.round(l.strokes) : ""}</td>
            <td class="actions">
              {#if flag}<span class="warn" aria-label={lengthFlagText(flag)}>{flag.kind === "missed_turn" ? "⇉" : "⇇"}</span>{/if}
              <button class="link" disabled={busy} title="Split into two lengths of half the time: a turn the watch missed" onclick={(e) => { e.stopPropagation(); onop({ op: "split_length", index: i }); }}>Split</button>
              <button class="link" disabled={busy || i + 1 >= view.swim.lengths.length} title="Make it one length with the next: a turn counted that was not" onclick={(e) => { e.stopPropagation(); onop({ op: "merge_lengths", index: i }); }}>Merge ↓</button>
              <button class="link" disabled={busy} title={l.active ? "Make it a rest at the wall" : "Make it a swum length"} onclick={(e) => { e.stopPropagation(); onop({ op: "length_active", index: i, active: !l.active }); }}>{l.active ? "Rest" : "Swum"}</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</section>

<style>
  .lengths {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }
  .head {
    gap: 10px;
    padding: 4px 8px;
  }
  .num {
    width: 4.5em;
  }
  .table {
    overflow: auto;
    flex: 1;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  th,
  td {
    padding: 2px 6px;
    text-align: right;
    white-space: nowrap;
  }
  th {
    position: sticky;
    top: 0;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }
  td:nth-child(5),
  th:nth-child(5),
  .actions {
    text-align: left;
  }
  tr {
    cursor: pointer;
  }
  .rest {
    color: var(--muted);
  }
  .flagged {
    background: color-mix(in srgb, var(--danger, #d33) 18%, transparent);
  }
  .picked {
    outline: 1px solid var(--accent);
  }
  .warn {
    color: var(--danger, #d33);
  }
</style>
