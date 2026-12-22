<script lang="ts">
  // Hosts one chart: asks it for requests, resolves them in one batch, then
  // mounts or updates it, and keeps it sized to the tile. With `onconfig`,
  // built-in charts can keep new settings for the tile (`ctx.saveConfig`).
  import { onDestroy } from "svelte";
  import { chartType, chartVersion } from "../charts/registry";
  import { currentTheme } from "../lib/appearance";
  import type { ColourTheme } from "../lib/themes";
  import { fontScale } from "../lib/display";
  import { paletteVersion } from "../lib/palette";
  import type { AnyChart, ChartContext, ChartInstance, DataResult } from "../charts/types";
  import { withDefaults } from "./page";
  import type { Tile } from "./page";
  import { effectiveConfig, tileDefaults } from "./tile-defaults";
  import { withSaveConfig } from "./context";

  // `settingsKey` finds the tile's settings for the activity's sport or sub-sport.
  let {
    tile,
    ctx: pageCtx,
    version,
    settingsKey = tile.id,
    onconfig,
  }: { tile: Tile; ctx: ChartContext; version: number; settingsKey?: string; onconfig?: (config: Record<string, unknown>) => void } = $props();

  // A new context remounts the chart, so this one changes only with the
  // page's, not with each new `onconfig` function.
  const saves = $derived(onconfig !== undefined);
  const ctx = $derived(saves ? withSaveConfig(pageCtx, (c) => onconfig?.(c)) : pageCtx);

  let el: HTMLDivElement | undefined = $state();
  let error = $state<string | null>(null);
  let loading = $state(false);
  let instance = $state.raw<ChartInstance<unknown> | null>(null);
  let mountedChart: AnyChart | null = null;
  let mountedCtx: ChartContext | null = null;
  let mountedTheme: ColourTheme | null = null;
  let lastKey = "";
  let seq = 0;

  async function refresh(chart: AnyChart, config: unknown, key: string) {
    if (!el) return;
    const mine = ++seq;
    loading = true;
    try {
      const requests = chart.requests(config, ctx);
      const data: DataResult[] = await ctx.fetch(requests);
      if (mine !== seq || !el) return;
      error = null;
      // A new context (activity, range, units, x axis) or colour theme
      // remounts the chart, since charts may keep the context they were
      // mounted with, and plugin frames copy the theme's colours.
      const theme = $currentTheme;
      if (instance && mountedChart === chart && mountedCtx === ctx && mountedTheme === theme) instance.update(data, config);
      else {
        instance?.destroy();
        instance = chart.mount(el, data, config, ctx);
        mountedChart = chart;
        mountedCtx = ctx;
        mountedTheme = theme;
        instance.resize(el.clientWidth, el.clientHeight);
      }
      lastKey = key;
    } catch (e) {
      if (mine === seq) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  $effect(() => {
    void $chartVersion;
    const chart = chartType(tile.chart);
    if (!chart) {
      error = `Unknown chart type “${tile.chart}”. Is its plugin installed and enabled?`;
      return;
    }
    const config = withDefaults(chart, effectiveConfig($tileDefaults, settingsKey, ctx.activity, tile.config));
    let requests: unknown;
    try {
      requests = chart.requests(config, ctx);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
      return;
    }
    // Text size changes chart margins, and sport and stream colours what
    // they draw with, so they redraw too.
    const key = JSON.stringify([tile.chart, config, requests, version, $fontScale, $paletteVersion]);
    if (key !== lastKey || ctx !== mountedCtx || $currentTheme !== mountedTheme) refresh(chart, config, key);
  });

  $effect(() => {
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      const { width, height } = entry.contentRect;
      if (width > 0 && height > 0) instance?.resize(width, height);
    });
    observer.observe(el);
    return () => observer.disconnect();
  });

  onDestroy(() => {
    seq++;
    instance?.destroy();
  });
</script>

<div class="tile-body" bind:this={el}></div>
{#if error}
  <div class="overlay error">{error}</div>
{:else if loading && !instance}
  <div class="overlay muted">Loading…</div>
{/if}

<style>
  .tile-body {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .overlay {
    position: absolute;
    inset: 0;
    padding: 8px;
    pointer-events: none;
  }
</style>
