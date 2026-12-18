<script lang="ts">
  // One capacity chart, redrawn when its series or width changes: the
  // forecast (mean ± 80% range) or prediction against actual.
  import type { CapacitySeries } from "../../api/bindings";
  import { drawCapacityForecast, drawPredictionActual } from "../../charts/planner";

  let {
    series,
    kind = "forecast",
    height = 260,
  }: { series: CapacitySeries | null; kind?: "forecast" | "calibration"; height?: number } = $props();

  let el = $state<HTMLElement>();
  let width = $state(0);

  $effect(() => {
    if (!el) return;
    const observer = new ResizeObserver(() => (width = el!.clientWidth));
    observer.observe(el);
    return () => observer.disconnect();
  });

  $effect(() => {
    if (!el || !series || width === 0) return;
    const draw = kind === "forecast" ? drawCapacityForecast : drawPredictionActual;
    draw(el, series, width, height);
  });
</script>

<div class="chart-host" style:height="{height}px" bind:this={el}></div>

<style>
  .chart-host {
    width: 100%;
  }
</style>
