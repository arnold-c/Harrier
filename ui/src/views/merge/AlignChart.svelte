<script lang="ts">
  // Two recordings of one stream drawn where a Combine places them, each
  // scaled to its own range, so a wrong offset shows as a visible shift.
  import { getStreams, inTauri } from "../../api/client";
  import type { StreamChannel } from "../../api/client";
  import { duration } from "../../lib/format";
  import { traceMeans } from "../../lib/merge";

  let {
    base,
    part,
    channel,
    offset,
  }: {
    base: number;
    part: number;
    channel: StreamChannel;
    /** Seconds from the base's start to the part's. */
    offset: number;
  } = $props();

  const WIDTH = 600;
  const HEIGHT = 90;
  const WINDOWS = [
    { label: "All of the overlap", seconds: null },
    { label: "First 10 min", seconds: 600 },
    { label: "First 2 min", seconds: 120 },
  ] as const;

  let shown = $state<number | null>(null);
  let data = $state<{ base: Float32Array; part: Float32Array } | null>(null);

  $effect(() => {
    const ids = [base, part];
    data = null;
    if (!inTauri()) return;
    Promise.all(ids.map((id) => getStreams(id, [channel]))).then(([b, p]) => {
      const empty = new Float32Array(0);
      data = { base: b.channels[channel] ?? empty, part: p.channels[channel] ?? empty };
    });
  });

  // The overlap, or the part's span when they do not overlap.
  const range = $derived.by(() => {
    if (!data) return null;
    const from = Math.max(0, offset);
    const end = Math.min(data.base.length, offset + data.part.length);
    const [lo, hi] = end > from ? [from, end] : [offset, offset + data.part.length];
    return [lo, shown === null ? hi : Math.min(hi, lo + shown)] as const;
  });

  function path(values: Float32Array, shift: number): string {
    if (!range) return "";
    const means = traceMeans(values, shift, range[0], range[1], WIDTH / 2);
    const finite = means.filter((v): v is number => v !== null);
    if (finite.length === 0) return "";
    const lo = Math.min(...finite);
    const span = Math.max(...finite) - lo || 1;
    let d = "";
    let pen = false;
    means.forEach((v, i) => {
      if (v === null) {
        pen = false;
        return;
      }
      d += `${pen ? "L" : "M"}${(i * 2).toFixed(1)},${(HEIGHT - 4 - ((v - lo) / span) * (HEIGHT - 8)).toFixed(1)}`;
      pen = true;
    });
    return d;
  }
</script>

<div class="align">
  <div class="row">
    <span class="muted grow">Check the alignment on {channel}: the lines should rise and fall together.</span>
    <select bind:value={shown} title="How much to show">
      {#each WINDOWS as w (w.label)}<option value={w.seconds}>{w.label}</option>{/each}
    </select>
  </div>
  {#if data && range}
    <svg viewBox="0 0 {WIDTH} {HEIGHT}" preserveAspectRatio="none" role="img" aria-label="Alignment of the two recordings">
      <path d={path(data.base, 0)} class="base" />
      <path d={path(data.part, offset)} class="part" />
    </svg>
    <div class="row muted legend">
      <span class="key base"></span>first part
      <span class="key part"></span>this part
      <span class="grow"></span>
      {duration(range[0])} – {duration(range[1])} into the first part
    </div>
  {:else}
    <p class="muted">Loading…</p>
  {/if}
</div>

<style>
  .align {
    display: grid;
    gap: 4px;
  }
  svg {
    width: 100%;
    height: 90px;
    background: var(--panel-2);
    border-radius: 4px;
  }
  path {
    fill: none;
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  .base {
    stroke: var(--accent);
  }
  .part {
    stroke: var(--danger);
  }
  .legend {
    font-size: calc(11px * var(--font-scale, 1));
  }
  .key {
    display: inline-block;
    width: 12px;
    height: 3px;
  }
  .key.base {
    background: var(--accent);
  }
  .key.part {
    background: var(--danger);
  }
</style>
