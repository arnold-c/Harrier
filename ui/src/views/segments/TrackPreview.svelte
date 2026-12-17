<script lang="ts">
  // A small north-up sketch of a GPS track, with its start (green) and end
  // (red) marked.
  import { projectTrack, svgPath } from "../../lib/track";

  let { points, width = 96, height = 64 }: { points: [number, number][]; width?: number; height?: number } = $props();

  const xy = $derived(projectTrack(points, width, height, 5));
  const d = $derived(svgPath(xy));
</script>

<svg class="track" viewBox={`0 0 ${width} ${height}`} {width} {height} role="img" aria-label="Track preview">
  {#if d}
    <path {d} />
    <circle class="end" cx={xy[xy.length - 1][0]} cy={xy[xy.length - 1][1]} r="2.5" />
    <circle class="start" cx={xy[0][0]} cy={xy[0][1]} r="2.5" />
  {:else}
    <text x={width / 2} y={height / 2} text-anchor="middle" dominant-baseline="middle">No GPS</text>
  {/if}
</svg>

<style>
  .track {
    flex: none;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--panel-2, rgba(128, 128, 128, 0.06));
  }
  path {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.6;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  .start {
    fill: #16a34a;
  }
  .end {
    fill: #dc2626;
  }
  text {
    font-size: 10px;
    fill: var(--muted);
  }
</style>
