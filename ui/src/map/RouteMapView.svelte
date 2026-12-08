<script module lang="ts">
  import type { StreamChannel } from "../api/bindings";

  export type MapConfig = { colour_by: StreamChannel | "none" };
</script>

<script lang="ts">
  // The route map tile: the route coloured by a channel and linked to the
  // plots, beside a panel of the activity's intervals and segments. Choosing
  // some highlights them and zooms the map and the plots to them. A chosen
  // segment lists its other efforts, filtered by date or fastest N, which
  // replay side by side from a common start.
  import { onMount, untrack } from "svelte";
  import type { Readable } from "svelte/store";
  import type { Map as MapLibre } from "maplibre-gl";
  import type { DataRequest, SegmentEffort, TestInterval } from "../api/bindings";
  import type { ChartContext, DataResult } from "../charts/types";
  import { nearestIndex, pick } from "../charts/util";
  import { NO_FILTER, effortColour, filterEfforts } from "../lib/efforts";
  import type { EffortFilter } from "../lib/efforts";
  import { distance, duration } from "../lib/format";
  import { RouteLayer, createMap, mapStyle } from "./maplibre";
  import { cumulative, effortProgress, fractionAt, passesNear, pointAlong, routeSlice } from "./replay";
  import type { LngLat, Progress } from "./replay";

  let { input, ctx }: { input: Readable<{ data: DataResult[]; config: MapConfig }>; ctx: ChartContext } = $props();

  /** How close to the route, in screen pixels, hovering counts. */
  const HOVER_PX = 12;

  let data = $state.raw<DataResult[]>([]);
  let config = $state.raw<MapConfig>({ colour_by: "none" });
  let tests = $state.raw<TestInterval[]>([]);

  const route = $derived(pick(data, "route")?.route ?? null);
  const series = $derived(new Map((pick(data, "streams")?.series ?? []).map((s) => [s.channel, s.y])));
  const hasTrack = $derived(!!route && route.coordinates.length >= 2);

  // --- Intervals and segments ---------------------------------------------

  type Item = { key: string; label: string; start_s: number; end_s: number; effort: SegmentEffort | null };

  const intervals = $derived<Item[]>([
    ...(pick(data, "laps")?.laps ?? []).map((l) => ({ key: `lap:${l.idx}`, label: `Lap ${l.idx + 1}`, start_s: l.start_s, end_s: l.end_s, effort: null })),
    ...tests.map((t) => ({ key: `test:${t.id}`, label: "Test interval", start_s: t.start_s, end_s: t.end_s, effort: null })),
  ]);
  const segments = $derived<Item[]>(
    (pick(data, "activity-efforts")?.efforts ?? []).map((e) => ({
      key: `seg:${e.id}`,
      label: e.segment_name ?? `Segment ${e.segment_id}`,
      start_s: e.start_s,
      end_s: e.end_s,
      effort: e,
    })),
  );

  /** Keys of the chosen items, in the order chosen; that order sets their colours. */
  let chosen = $state<string[]>([]);
  const chosenItems = $derived(chosen.map((k) => [...intervals, ...segments].find((i) => i.key === k)).filter((i): i is Item => !!i));
  /** The last chosen segment effort, whose other efforts are listed. */
  const focus = $derived([...chosenItems].reverse().find((i) => i.effort)?.effort ?? null);
  const focusId = $derived(focus?.id ?? null);

  let panelOpen = $state(true);

  const colourOf = (key: string) => effortColour(chosen.indexOf(key));

  /** Seconds after the start as an x value of the plots. */
  function xAt(seconds: number): number {
    if (ctx.xAxis === "time") return seconds;
    const d = series.get("distance");
    const v = d?.[Math.max(0, Math.min(d.length - 1, Math.round(seconds)))];
    return v !== undefined && Number.isFinite(v) ? v : seconds;
  }

  /** Zooms the map and the plots to the chosen items, or back out. */
  function frame() {
    const items = chosenItems;
    if (items.length === 0) {
      ctx.setZoom?.(null);
      if (route && hasTrack) layer?.fit(route.coordinates);
      return;
    }
    const [a, b] = [Math.min(...items.map((i) => i.start_s)), Math.max(...items.map((i) => i.end_s))];
    const [x0, x1] = [xAt(a), xAt(b)];
    const pad = (x1 - x0) * 0.05;
    ctx.setZoom?.([x0 - pad, x1 + pad]);
    if (route) layer?.fit(items.flatMap((i) => routeSlice(route, i.start_s, i.end_s)));
  }

  function toggle(key: string) {
    chosen = chosen.includes(key) ? chosen.filter((k) => k !== key) : [...chosen, key];
    frame();
  }

  function clearChosen() {
    chosen = [];
    frame();
  }

  // --- Other efforts and the replay -----------------------------------------

  let others = $state.raw<SegmentEffort[]>([]);
  let filter = $state<EffortFilter>({ ...NO_FILTER });
  /** Efforts left out of the replay. */
  let dropped = $state<number[]>([]);
  const shown = $derived(filterEfforts(others, filter));
  const racing = $derived(shown.filter((e) => !dropped.includes(e.id ?? -1)));
  const rankOf = $derived(new Map([...others].sort((a, b) => a.elapsed_s - b.elapsed_s).map((e, i) => [e.id, i + 1])));
  const colourFor = (e: SegmentEffort) => effortColour(Math.max(0, shown.indexOf(e)));

  $effect(() => {
    const id = focusId;
    untrack(() => {
      stopReplay();
      others = [];
      dropped = [];
      const f = focus;
      if (id === null || !f) return;
      ctx.fetch([{ kind: "segment-efforts", segment: f.segment_id }]).then(([r]) => {
        if (focusId === id && r?.kind === "segment-efforts") others = r.efforts;
      });
    });
  });

  type Racer = { effort: SegmentEffort; colour: string; progress: Progress; length: number };
  let racers = $state.raw<Racer[]>([]);
  let path: LngLat[] = [];
  let pathCum: number[] = [];
  let t = $state(0);
  let rate = $state(10);
  let playing = $state(false);
  let loading = $state(false);
  let replayError = $state<string | null>(null);
  let raf = 0;
  let last = 0;
  const total = $derived(racers.reduce((m, r) => Math.max(m, r.progress.elapsed), 0));

  const sampleWindow = (e: SegmentEffort): [number, number] => [Math.floor(e.start_s) - 1, Math.ceil(e.end_s) + 1];

  /** The replay path: this activity's own track through the segment. */
  function pathFrom(result: DataResult | undefined, f: SegmentEffort): LngLat[] {
    if (result?.kind === "streams") {
      const lat = result.series.find((s) => s.channel === "lat");
      const lon = result.series.find((s) => s.channel === "lon");
      if (lat && lon) {
        const pts: LngLat[] = [];
        lat.y.forEach((y, i) => {
          if (Number.isFinite(y) && Number.isFinite(lon.y[i])) pts.push([lon.y[i], y]);
        });
        if (pts.length >= 2) return pts;
      }
    }
    return route ? routeSlice(route, f.start_s, f.end_s) : [];
  }

  async function startReplay() {
    const f = focus;
    if (!f || racing.length === 0) return;
    stopReplay();
    loading = true;
    replayError = null;
    const field = racing;
    const requests: DataRequest[] = [
      { kind: "streams", activity: f.activity_id, channels: ["lat", "lon"], window: [Math.floor(f.start_s), Math.ceil(f.end_s)], max_points: 1_000_000 },
      ...field.map((e): DataRequest => ({ kind: "streams", activity: e.activity_id, channels: ["distance"], window: sampleWindow(e), max_points: 1_000_000 })),
    ];
    try {
      const [ref, ...results] = await ctx.fetch(requests);
      if (focusId !== f.id) return;
      path = pathFrom(ref, f);
      pathCum = cumulative(path);
      racers = field.flatMap((e, i) => {
        const r = results[i];
        const d = r?.kind === "streams" ? r.series.find((s) => s.channel === "distance") : undefined;
        const progress = d ? effortProgress(d.x, d.y, e.start_s, e.end_s) : null;
        const length = (e.avg_speed ?? 0) * e.elapsed_s;
        return progress ? [{ effort: e, colour: colourFor(e), progress, length }] : [];
      });
      if (path.length < 2 || racers.length === 0) replayError = "No distance data to replay these efforts.";
      else play();
    } finally {
      loading = false;
    }
  }

  function tick(now: number) {
    if (!playing) return;
    t = Math.min(total, t + ((now - last) / 1000) * rate);
    last = now;
    if (t >= total) playing = false;
    else raf = requestAnimationFrame(tick);
  }

  function play() {
    if (t >= total) t = 0;
    playing = true;
    last = performance.now();
    cancelAnimationFrame(raf);
    raf = requestAnimationFrame(tick);
  }

  function pause() {
    playing = false;
    cancelAnimationFrame(raf);
  }

  function stopReplay() {
    pause();
    racers = [];
    t = 0;
    layer?.ride([]);
  }

  /** Racers by position: finishers by time, then the rest by distance covered. */
  const standings = $derived(
    racers
      .map((r) => ({ ...r, f: fractionAt(r.progress, t), done: r.progress.elapsed <= t }))
      .sort((a, b) => (a.done && b.done ? a.progress.elapsed - b.progress.elapsed : a.done ? -1 : b.done ? 1 : b.f - a.f)),
  );

  // Riders on the map, and this activity's crosshair on the plots.
  $effect(() => {
    const time = t;
    const rs = racers;
    if (!layer || rs.length === 0 || path.length < 2) return;
    layer.ride(rs.map((r) => ({ coord: pointAlong(path, pathCum, fractionAt(r.progress, time)), colour: r.colour })));
    const mine = rs.find((r) => r.effort.activity_id === ctx.activity?.id);
    if (mine) ctx.setHover(xAt(mine.effort.start_s + Math.min(time, mine.progress.elapsed)));
  });

  // --- The map --------------------------------------------------------------

  let mapEl: HTMLDivElement | undefined = $state();
  let map: MapLibre | null = null;
  let layer: RouteLayer | null = null;
  let ready = $state(false);
  let drawnLength = -1;

  /** The x value (seconds or metres) of route point `i`. */
  function xOf(i: number): number | null {
    if (!route) return null;
    const sample = route.index[i];
    if (ctx.xAxis === "distance") {
      const d = series.get("distance")?.[sample];
      return d !== undefined && Number.isFinite(d) ? d : null;
    }
    return sample;
  }

  /** The x value a fraction `k` of the way from route point `i` to the next. */
  function xBetween(i: number, k: number): number | null {
    const [a, b] = [xOf(i), xOf(Math.min(i + 1, (route?.index.length ?? 1) - 1))];
    return a === null || b === null ? a : a + (b - a) * k;
  }

  /** The route point nearest an x value. */
  function pointAt(x: number): number | null {
    if (!route || route.index.length === 0) return null;
    if (ctx.xAxis === "time") return nearestIndex(route.index, x);
    const dist = series.get("distance");
    if (!dist) return null;
    return nearestIndex(
      route.index.map((s) => dist[s]),
      x,
    );
  }

  // Draw the route, fitting the map when it is new.
  $effect(() => {
    const r = route;
    const c = config.colour_by;
    if (!ready || !layer || !r || r.coordinates.length < 2) return;
    const values = c === "none" ? null : r.index.map((s) => series.get(c)?.[s] ?? null);
    const fresh = r.coordinates.length !== drawnLength;
    drawnLength = r.coordinates.length;
    layer.show(r.coordinates, values, fresh);
  });

  // Highlight the chosen items.
  $effect(() => {
    const r = route;
    const items = chosenItems;
    if (!ready || !layer) return;
    layer.highlight(r ? items.map((i) => ({ coords: routeSlice(r, i.start_s, i.end_s), colour: colourOf(i.key) })) : []);
  });

  onMount(() => {
    let destroyed = false;
    const unsubs: (() => void)[] = [
      input.subscribe((v) => {
        data = v.data;
        config = v.config;
      }),
    ];
    if (ctx.actions) unsubs.push(ctx.actions.detail.subscribe((d) => (tests = d?.test_intervals ?? [])));
    mapStyle().then((style) => {
      if (destroyed || !mapEl) return;
      map = createMap(mapEl, style);
      layer = new RouteLayer(map);
      ready = true;
      // Hovering near the route marks every pass of that spot on the plots,
      // the nearest as the crosshair.
      let hovering = false;
      const leave = () => {
        if (!hovering) return;
        hovering = false;
        ctx.setHover(null);
        ctx.setHoverMarks?.([]);
      };
      map.on("mousemove", (e) => {
        if (!route || !map) return leave();
        const at: LngLat = [e.lngLat.lng, e.lngLat.lat];
        const metresPerPixel = (156_543.034 * Math.cos((at[1] * Math.PI) / 180)) / 2 ** map.getZoom();
        const passes = passesNear(route.coordinates, at, HOVER_PX * metresPerPixel);
        const xs = passes.map((p) => xBetween(p.i, p.k)).filter((x): x is number => x !== null);
        if (xs.length === 0) return leave();
        hovering = true;
        const nearest = passes.reduce((a, b) => (b.d < a.d ? b : a));
        ctx.setHover(xBetween(nearest.i, nearest.k));
        ctx.setHoverMarks?.(xs);
      });
      map.on("mouseout", leave);
      unsubs.push(
        ctx.hover.subscribe((x) => {
          const i = x === null ? null : pointAt(x);
          layer?.hover(route && i !== null ? route.coordinates[i] : null);
        }),
        ctx.selection.subscribe((sel) => {
          if (!route) return;
          if (!sel) return layer?.select([]);
          const [a, b] = [pointAt(sel[0]), pointAt(sel[1])];
          layer?.select(a !== null && b !== null ? route.coordinates.slice(a, b + 1) : []);
        }),
      );
    });
    return () => {
      destroyed = true;
      pause();
      unsubs.forEach((u) => u());
      if (chosen.length > 0) ctx.setZoom?.(null);
      map?.remove();
    };
  });

  export function resize() {
    map?.resize();
  }
</script>

<div class="route-map">
  {#if panelOpen}
    <aside>
      <div class="row head">
        <b class="grow">Intervals and segments</b>
        {#if chosen.length > 0}<button onclick={clearChosen} title="Show the whole activity">Clear</button>{/if}
        <button onclick={() => (panelOpen = false)} title="Hide this panel">‹</button>
      </div>
      {#each [{ name: "Intervals", items: intervals, empty: "No laps." }, { name: "Segments", items: segments, empty: "No segments on this activity." }] as group (group.name)}
        <h5>{group.name}</h5>
        {#each group.items as it (it.key)}
          <button class="item" class:on={chosen.includes(it.key)} onclick={() => toggle(it.key)} title="Show on the map and plots">
            <span class="swatch" style:background={chosen.includes(it.key) ? colourOf(it.key) : "transparent"}></span>
            <span class="grow label">{it.label}</span>
            <span class="muted">{duration(it.end_s - it.start_s)}</span>
          </button>
        {:else}
          <p class="muted note">{group.empty}</p>
        {/each}
      {/each}

      {#if focus}
        <h5>Efforts on {focus.segment_name ?? "this segment"}</h5>
        <div class="filters">
          <label>From <input type="date" bind:value={filter.from} /></label>
          <label>To <input type="date" bind:value={filter.to} /></label>
          <label>Fastest <input type="number" min="1" placeholder="all" bind:value={filter.top} /></label>
        </div>
        {#each shown as e (e.id)}
          <label class="item effort">
            <input
              type="checkbox"
              checked={!dropped.includes(e.id ?? -1)}
              onchange={() => (dropped = dropped.includes(e.id ?? -1) ? dropped.filter((d) => d !== e.id) : [...dropped, e.id ?? -1])}
            />
            <span class="swatch" style:background={colourFor(e)}></span>
            <span class="grow label">#{rankOf.get(e.id)} {e.date}{e.id === focus.id ? " (this)" : ""}</span>
            <span class="num">{duration(e.elapsed_s)}</span>
          </label>
        {:else}
          <p class="muted note">{others.length ? "No efforts match." : "Loading…"}</p>
        {/each}
        <div class="row controls">
          <button class="primary" onclick={startReplay} disabled={loading || racing.length === 0}>
            {loading ? "Loading…" : `Replay ${racing.length}`}
          </button>
          {#if racers.length > 0}
            <button onclick={() => (playing ? pause() : play())}>{playing ? "Pause" : "Play"}</button>
            <select bind:value={rate} title="Replay speed">
              {#each [1, 2, 5, 10, 30, 60] as r (r)}<option value={r}>{r}×</option>{/each}
            </select>
            <button onclick={stopReplay} title="Stop the replay">✕</button>
          {/if}
        </div>
        {#if replayError}<p class="error note">{replayError}</p>{/if}
        {#if racers.length > 0}
          <input class="scrub" type="range" min="0" max={total} step="0.1" bind:value={t} oninput={pause} />
          <div class="muted note">{duration(t)} / {duration(total)}</div>
          <ol class="standings">
            {#each standings as s, i (s.effort.id)}
              <li>
                <span class="rank">{i + 1}</span>
                <span class="swatch" style:background={s.colour}></span>
                <span class="grow label">{s.effort.date}</span>
                <span class="num">
                  {s.done ? duration(s.progress.elapsed) : `${Math.round(s.f * 100)}%`}
                  {#if !s.done && standings[0] !== s}
                    <span class="muted">−{distance((standings[0].f - s.f) * s.length, ctx.units, 2)}</span>
                  {/if}
                </span>
              </li>
            {/each}
          </ol>
        {/if}
      {/if}
    </aside>
  {:else}
    <button class="open" onclick={() => (panelOpen = true)} title="Show intervals and segments">☰</button>
  {/if}
  <div class="map-wrap">
    <div class="map" bind:this={mapEl}></div>
    {#if route && !hasTrack}<p class="muted no-track">This activity has no GPS track.</p>{/if}
  </div>
</div>

<style>
  .route-map {
    position: absolute;
    inset: 0;
    display: flex;
  }
  aside {
    width: 240px;
    flex: none;
    overflow: auto;
    border-right: 1px solid var(--border);
    padding: 4px 6px;
    font-size: calc(12px * var(--font-scale, 1));
  }
  .head {
    position: sticky;
    top: 0;
    background: var(--panel);
    padding-bottom: 2px;
  }
  .head button {
    padding: 0 6px;
  }
  h5 {
    margin: 8px 0 2px;
    color: var(--muted);
    font-weight: 600;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 2px 4px;
    border: 1px solid transparent;
    background: transparent;
    text-align: left;
    font: inherit;
    cursor: pointer;
  }
  .item.on {
    background: var(--selection);
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .swatch {
    width: 10px;
    height: 10px;
    flex: none;
    border-radius: 50%;
    border: 1px solid var(--border);
  }
  .note {
    margin: 2px 4px;
  }
  .filters {
    display: grid;
    gap: 2px;
    margin-bottom: 4px;
  }
  .filters label {
    display: flex;
    justify-content: space-between;
    gap: 6px;
  }
  .filters input {
    width: 130px;
  }
  .controls {
    flex-wrap: wrap;
    margin: 6px 0 4px;
  }
  .scrub {
    width: 100%;
  }
  .standings {
    list-style: none;
    margin: 4px 0;
    padding: 0;
  }
  .rank {
    width: 1.5em;
    text-align: right;
    color: var(--muted);
  }
  .standings li {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .num {
    font-variant-numeric: tabular-nums;
  }
  .open {
    position: absolute;
    top: 6px;
    left: 6px;
    z-index: 2;
  }
  .map-wrap {
    position: relative;
    flex: 1;
    min-width: 0;
  }
  .map {
    position: absolute;
    inset: 0;
  }
  .no-track {
    position: absolute;
    inset: 0;
    padding: 8px;
    margin: 0;
    background: var(--panel);
  }
</style>
