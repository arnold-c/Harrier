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
  import { writable } from "svelte/store";
  import type { Readable } from "svelte/store";
  import type { Map as MapLibre } from "maplibre-gl";
  import type { DataRequest, Lap, SegmentEffort, TestInterval } from "../api/bindings";
  import { nestLaps } from "../charts/laps";
  import { rangeStatsPane } from "../charts/range-stats";
  import type { ChartContext, ChosenRange, DataResult } from "../charts/types";
  import { nearestIndex, pick } from "../charts/util";
  import { NO_FILTER, effortColour, filterEfforts } from "../lib/efforts";
  import type { EffortFilter } from "../lib/efforts";
  import { SPORT_COLOURS, distance, duration } from "../lib/format";
  import { applyChoice, chooseByClick } from "../charts/choice";
  import { RouteLayer, createMap, mapStyle } from "./maplibre";
  import { mergeExtent, mergeExtentFor, mergeFieldHighlights } from "../app/review";
  import { createClock } from "../lib/clock";
  import ReplayControls from "./ReplayControls.svelte";
  import { cumulative, effortRequest, fractionAt, passesNear, pointAlong, progressFrom, routeSlice } from "./replay";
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

  type Item = {
    key: string;
    label: string;
    start_s: number;
    end_s: number;
    effort: SegmentEffort | null;
    /** A group's part (a triathlon's leg or transition), shown above its laps, in its sport's colour. */
    part?: string;
    nested?: boolean;
  };

  const lapItem = (l: Lap, label: string, nested = false): Item => ({ key: `lap:${l.idx}`, label, start_s: l.start_s, end_s: l.end_s, effort: null, nested });
  /** Laps, or on a group's combined activity each part above its own laps. */
  const lapItems = $derived.by((): Item[] => {
    const laps = pick(data, "laps")?.laps ?? [];
    const parts = pick(data, "laps")?.parts ?? [];
    if (parts.length === 0) return laps.map((l) => lapItem(l, `Lap ${l.idx + 1}`));
    const { nested, loose } = nestLaps(laps, parts);
    return [
      ...nested.flatMap(({ part, laps: own }) => [
        {
          key: `part:${part.idx}`,
          label: part.name,
          start_s: part.start_s,
          end_s: part.end_s,
          effort: null,
          part: part.sport ? SPORT_COLOURS[part.sport] : "var(--muted)",
        },
        ...own.map((l, k) => lapItem(l, `Lap ${k + 1}`, true)),
      ]),
      ...loose.map((l) => lapItem(l, `Lap ${l.idx + 1}`)),
    ];
  });
  const intervals = $derived<Item[]>([
    ...lapItems,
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

  // The laps and segments chosen here or in another list of the activity's
  // pages (the plots', the laps table's), shared so each shows the others'.
  const chosenStore = untrack(() => ctx.chosen) ?? writable<ChosenRange[]>([]);
  const selectionStore = untrack(() => ctx.selection);
  /** Keys of the chosen items, in the order chosen; that order sets their colours. */
  const chosen = $derived($chosenStore.map((c) => c.key));
  /** The item shift-click ranges start from. */
  let anchor: string | null = null;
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

  /**
   * Chooses items for every page of the activity: plain click only `key`
   * (again, none), shift-click the run from the anchor within `group`,
   * cmd/ctrl-click adds or removes. The plots zoom to them and the map
   * frames them.
   */
  function choose(key: string, group: Item[], e: MouseEvent) {
    anchor = chooseByClick(ctx, $chosenStore, anchor, group, key, e, series.get("distance") ?? null);
  }

  function clearChosen() {
    anchor = null;
    applyChoice(ctx, [], null);
  }

  /** What a stretch is called when it is one of the panel's items. */
  function labelFor(r: { start_s: number; end_s: number }): string | null {
    return [...intervals, ...segments].find((i) => Math.abs(i.start_s - r.start_s) < 1 && Math.abs(i.end_s - r.end_s) < 1)?.label ?? null;
  }

  /** Places the numbers of the hovered item or the selection under the panel's lists. */
  function statsPane(node: HTMLElement) {
    const pane = rangeStatsPane(ctx, { distance: () => series.get("distance") ?? null, labelFor });
    node.appendChild(pane.el);
    return { destroy: pane.destroy };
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
  // The chart remounts with a new context, so its first clock is the one.
  const clock = untrack(() => ctx.replay) ?? createClock();
  let loading = $state(false);
  let replayError = $state<string | null>(null);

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
      ...field.map((e) => effortRequest(e)),
    ];
    try {
      const [ref, ...results] = await ctx.fetch(requests);
      if (focusId !== f.id) return;
      path = pathFrom(ref, f);
      pathCum = cumulative(path);
      racers = field.flatMap((e, i) => {
        const progress = progressFrom(results[i], e);
        const length = (e.avg_speed ?? 0) * e.elapsed_s;
        return progress ? [{ effort: e, colour: colourFor(e), progress, length }] : [];
      });
      if (path.length < 2 || racers.length === 0) replayError = "No distance data to replay these efforts.";
      else {
        clock.setTotal(racers.reduce((m, r) => Math.max(m, r.progress.elapsed), 0));
        clock.play();
      }
    } finally {
      loading = false;
    }
  }

  function stopReplay() {
    clock.setTotal(0);
    racers = [];
    layer?.ride([]);
  }

  /** Racers by position: finishers by time, then the rest by distance covered. */
  const standings = $derived(
    racers
      .map((r) => ({ ...r, f: fractionAt(r.progress, $clock.t), done: r.progress.elapsed <= $clock.t }))
      .sort((a, b) => (a.done && b.done ? a.progress.elapsed - b.progress.elapsed : a.done ? -1 : b.done ? 1 : b.f - a.f)),
  );

  // Riders on the map, and this activity's crosshair on the plots.
  $effect(() => {
    const time = $clock.t;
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

  /**
   * What the map shows with nothing chosen: the route, or on a Stack
   * merge's pages the box around every part's route, so switching between
   * them keeps the map still.
   */
  const whole = $derived.by((): LngLat[] => {
    const b = mergeExtentFor($mergeExtent, ctx.activity?.id)?.bounds;
    if (b) return [[b.min_lon, b.min_lat], [b.max_lon, b.max_lat]];
    return route?.coordinates ?? [];
  });

  // Draw the route, fitting the map when it is new.
  $effect(() => {
    const r = route;
    const c = config.colour_by;
    if (!ready || !layer || !r || r.coordinates.length < 2) return;
    const values = c === "none" ? null : r.index.map((s) => series.get(c)?.[s] ?? null);
    const fresh = r.coordinates.length !== drawnLength;
    drawnLength = r.coordinates.length;
    layer.show(r.coordinates, values, fresh, untrack(() => whole));
  });

  // On an Extend merge preview with a part picked, its stretch reads bright
  // over the dimmed route.
  const mergeStretch = $derived(
    ctx.activity && $mergeFieldHighlights?.previewId === ctx.activity.id ? ($mergeFieldHighlights.stretch ?? null) : null,
  );
  $effect(() => {
    const [r, s] = [route, mergeStretch];
    if (!ready || !layer) return;
    layer.showStretch(r && s ? routeSlice(r, s[0], s[1]) : null);
  });

  // Light up the lap, part or effort hovered here or in another list.
  let hovered = $state<{ start_s: number; end_s: number } | null>(null);
  $effect(() => {
    const [r, h] = [route, hovered];
    if (!ready || !layer) return;
    layer.hoverStretch(r && h ? routeSlice(r, h.start_s, h.end_s) : []);
  });

  // Highlight the chosen items.
  $effect(() => {
    const r = route;
    const items = chosenItems;
    if (!ready || !layer) return;
    layer.highlight(r ? items.map((i) => ({ coords: routeSlice(r, i.start_s, i.end_s), colour: colourOf(i.key) })) : []);
  });

  /** The stretch of route the plots' selection covers. */
  const selectedStretch = $derived.by((): LngLat[] => {
    const [r, sel] = [route, $selectionStore];
    if (!r || !sel) return [];
    const [a, b] = [pointAt(sel[0]), pointAt(sel[1])];
    return a !== null && b !== null ? r.coordinates.slice(a, b + 1) : [];
  });

  // Mark a brushed selection; chosen items show in their own colours.
  $effect(() => {
    const stretch = chosenItems.length > 0 ? [] : selectedStretch;
    if (!ready || !layer) return;
    layer.select(stretch);
  });

  // Frame the chosen items, else the selection, else the whole route,
  // whichever page or list chose them. After the route is drawn.
  $effect(() => {
    const r = route;
    const items = chosenItems;
    const stretch = selectedStretch;
    if (!ready || !layer || !r || r.coordinates.length < 2) return;
    const target = items.length > 0 ? items.flatMap((i) => routeSlice(r, i.start_s, i.end_s)) : stretch.length >= 2 ? stretch : null;
    const all = whole;
    untrack(() => layer!.frame(target, all));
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
    if (ctx.hoverRange) unsubs.push(ctx.hoverRange.subscribe((h) => (hovered = h)));
    mapStyle(ctx.theme).then((style) => {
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
      );
    });
    return () => {
      destroyed = true;
      clock.pause();
      unsubs.forEach((u) => u());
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
        {#if chosen.length > 0 || $selectionStore}<button onclick={clearChosen} title="Unchoose the laps and segments, clear the selection and show the whole activity">Clear</button>{/if}
        <button onclick={() => (panelOpen = false)} title="Hide this panel">‹</button>
      </div>
      <!-- The lists scroll above the numbers of the hovered item or the selection. -->
      <div class="lists">
      {#each [{ name: "Intervals", items: intervals, empty: "No laps." }, { name: "Segments", items: segments, empty: "No segments on this activity." }] as group (group.name)}
        <h5>{group.name}</h5>
        {#each group.items as it (it.key)}
          <button
            class="item"
            class:on={chosen.includes(it.key)}
            class:part={!!it.part}
            class:nested={it.nested}
            style:border-left-color={it.part}
            class:hovered={hovered !== null && hovered.start_s === it.start_s && hovered.end_s === it.end_s}
            onclick={(e) => choose(it.key, group.items, e)}
            onmouseenter={() => ctx.setHoverRange?.({ start_s: it.start_s, end_s: it.end_s })}
            onmouseleave={() => ctx.setHoverRange?.(null)}
            title="Show on the map and plots (shift-click for a range, ⌘/ctrl-click to add)"
          >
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
        </div>
        {#if replayError}<p class="error note">{replayError}</p>{/if}
        {#if racers.length > 0}
          <ReplayControls {clock} onstop={stopReplay} />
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
      </div>
      <div class="stats-slot" use:statsPane></div>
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
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-right: 1px solid var(--border);
    font-size: calc(12px * var(--font-scale, 1));
  }
  .head {
    flex: none;
    background: var(--panel);
    padding: 4px 6px 2px;
  }
  .lists {
    flex: 1 1 auto;
    min-height: 0;
    overflow: auto;
    padding: 0 6px 4px;
  }
  /* The numbers' pane sizes itself against the panel. */
  .stats-slot {
    display: contents;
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
    user-select: none;
  }
  .item.on {
    background: var(--selection);
  }
  /* A group's part above its own laps. */
  .item.part {
    font-weight: 600;
    border-left: 3px solid var(--muted);
    background: color-mix(in srgb, var(--accent) 8%, transparent);
  }
  .item.part.on {
    background: var(--selection);
  }
  .item.nested {
    padding-left: 18px;
  }
  .item.hovered {
    outline: 1px solid var(--accent);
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
