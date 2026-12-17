<script lang="ts">
  // A workout's profile: each step a bar (or slope, when ramped) as tall as
  // its intensity factor, coloured by what the step is for.
  import type { PreviewStep, Sport } from "../../api/bindings";
  import { duration } from "../../lib/format";
  import { INTENSITY_COLOURS, resolvedText } from "../../lib/workouts";

  let { steps, sport, height = 90 }: { steps: PreviewStep[]; sport: Sport; height?: number } = $props();

  const WIDTH = 600;
  const total = $derived(Math.max(1, steps.reduce((s, p) => s + p.duration_s, 0)));
  const top = $derived(Math.max(1.2, ...steps.map((s) => Math.max(s.if_start, s.if_end))));
  const x = (t: number) => (t / total) * WIDTH;
  const y = (v: number) => height - (Math.max(0, v) / top) * (height - 4);

  function title(s: PreviewStep): string {
    const parts = [s.label ?? "", duration(s.duration_s)];
    if (s.target) parts.push(resolvedText(s.target, sport));
    parts.push(`IF ${s.if_start === s.if_end ? s.if_start.toFixed(2) : `${s.if_start.toFixed(2)}→${s.if_end.toFixed(2)}`}`);
    return parts.filter(Boolean).join(" · ");
  }
</script>

<svg viewBox={`0 0 ${WIDTH} ${height}`} preserveAspectRatio="none" class="chart" role="img" aria-label="Workout profile">
  <line x1="0" x2={WIDTH} y1={y(1)} y2={y(1)} class="ftp" />
  {#each steps as s, i (i)}
    <polygon
      points={`${x(s.start_s)},${height} ${x(s.start_s)},${y(s.if_start)} ${x(s.start_s + s.duration_s)},${y(s.if_end)} ${x(s.start_s + s.duration_s)},${height}`}
      fill={INTENSITY_COLOURS[s.intensity]}
      opacity="0.85"
    >
      <title>{title(s)}</title>
    </polygon>
  {/each}
</svg>

<style>
  .chart {
    width: 100%;
    height: 90px;
    background: var(--panel-2);
    border-radius: 4px;
  }
  .ftp {
    stroke: var(--muted);
    stroke-dasharray: 3 3;
    stroke-width: 1;
  }
</style>
