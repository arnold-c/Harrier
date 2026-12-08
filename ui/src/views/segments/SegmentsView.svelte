<script lang="ts">
  // Segments: the list, and for one segment its map, every effort (best
  // first), a progression chart coloured by season with personal bests
  // marked, and an overlay of the efforts chosen by date, fastest N and
  // ticks, along the segment.
  import * as d3 from "d3";
  import { onDestroy } from "svelte";
  import type { Map as MapLibre } from "maplibre-gl";
  import { api, errorMessage, resolve } from "../../api/client";
  import type { StreamChannel as Channel, Season, SegmentEffort, SegmentInfo } from "../../api/client";
  import { CHANNEL_LABELS, channelDisplay } from "../../charts/util";
  import { SPORT_LABELS, distance, duration, elevation, parseDate, speed } from "../../lib/format";
  import { openActivity } from "../../layout/context";
  import { askConfirm, askText } from "../../lib/ask";
  import { NO_FILTER, effortColour, filterEfforts } from "../../lib/efforts";
  import type { EffortFilter } from "../../lib/efforts";
  import { RouteLayer, createMap, mapStyle } from "../../map/maplibre";
  import { dataVersion, units } from "../../state/context";

  const OVERLAY_CHANNELS: Channel[] = ["power", "hr", "speed", "cadence", "alt"];

  let segments = $state<SegmentInfo[]>([]);
  let selected = $state<SegmentInfo | null>(null);
  let efforts = $state<SegmentEffort[]>([]);
  let seasons = $state<Season[]>([]);
  let filter = $state<EffortFilter>({ ...NO_FILTER });
  /** Efforts unticked for the overlay. */
  let dropped = $state<number[]>([]);
  let overlayChannel = $state<Channel>("power");
  let overlayX = $state<"distance" | "time">("distance");
  let error = $state<string | null>(null);
  let mapEl: HTMLDivElement | undefined = $state();
  let progressEl: SVGSVGElement | undefined = $state();
  let overlayEl: SVGSVGElement | undefined = $state();
  let map: MapLibre | null = null;

  $effect(() => {
    void $dataVersion;
    Promise.all([api.segmentsList(), api.seasonsList()])
      .then(([s, se]) => {
        segments = s;
        seasons = se;
        if (selected) selected = s.find((x) => x.id === selected!.id) ?? null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const selectedId = $derived(selected?.id);

  // A new segment starts with every effort and no filter.
  $effect(() => {
    void selectedId;
    filter = { ...NO_FILTER };
    dropped = [];
    efforts = [];
  });

  $effect(() => {
    void $dataVersion;
    const id = selectedId;
    if (id === undefined) return;
    api.segmentsEfforts(id).then((e) => (efforts = e)).catch((e) => (error = errorMessage(e)));
  });

  const shown = $derived(filterEfforts(efforts, filter));
  const chosen = $derived(shown.filter((e) => !dropped.includes(e.id ?? -1)));
  const rankOf = $derived(new Map(efforts.map((e, i) => [e.id, i + 1])));
  const colourOf = (e: SegmentEffort) => effortColour(Math.max(0, shown.indexOf(e)));

  function toggle(e: SegmentEffort) {
    const id = e.id ?? -1;
    dropped = dropped.includes(id) ? dropped.filter((d) => d !== id) : [...dropped, id];
  }

  function tickAll(on: boolean) {
    dropped = on ? [] : shown.map((e) => e.id ?? -1);
  }

  // The segment's map.
  $effect(() => {
    const seg = selected;
    if (!mapEl || !seg) return;
    mapStyle().then((style) => {
      map?.remove();
      map = createMap(mapEl!, style);
      new RouteLayer(map).show(seg.geometry.polyline.map(([lat, lon]) => [lon, lat] as [number, number]), null);
    });
  });
  onDestroy(() => map?.remove());

  const best = $derived(efforts.length ? Math.min(...efforts.map((e) => e.elapsed_s)) : null);

  // Progression: elapsed time by date, coloured by season, PBs marked.
  $effect(() => {
    if (!progressEl) return;
    const svg = d3.select(progressEl);
    svg.selectAll("*").remove();
    const pts = efforts.filter((e) => e.date).map((e) => ({ ...e, d: parseDate(e.date!) })).sort((a, b) => a.d.getTime() - b.d.getTime());
    if (pts.length === 0) return;
    const w = 520;
    const h = 200;
    const m = { l: 48, r: 10, t: 10, b: 22 };
    svg.attr("width", w).attr("height", h);
    const x = d3.scaleTime().domain(d3.extent(pts, (p) => p.d) as [Date, Date]).range([m.l, w - m.r]);
    const y = d3.scaleLinear().domain(d3.extent(pts, (p) => p.elapsed_s) as [number, number]).nice().range([m.t, h - m.b]);
    svg.append("g").attr("transform", `translate(0,${h - m.b})`).call(d3.axisBottom(x).ticks(5));
    svg.append("g").attr("transform", `translate(${m.l},0)`).call(d3.axisLeft(y).ticks(5).tickFormat((v) => duration(Number(v))));
    let pb = Infinity;
    const seasonOf = (date: string) => seasons.find((s) => s.start_date <= date && date <= s.end_date);
    for (const p of pts) {
      const isPb = p.elapsed_s < pb;
      pb = Math.min(pb, p.elapsed_s);
      svg
        .append("circle")
        .attr("cx", x(p.d))
        .attr("cy", y(p.elapsed_s))
        .attr("r", isPb ? 6 : 4)
        .attr("fill", seasonOf(p.date!)?.colour ?? "var(--accent)")
        .attr("stroke", isPb ? "var(--fg)" : "none")
        .style("cursor", "pointer")
        .on("click", () => openActivity(p.activity_id))
        .append("title")
        .text(`${p.date}: ${duration(p.elapsed_s)}${isPb ? " (PB)" : ""}`);
    }
  });

  // Overlay of the chosen efforts: one channel against distance along the
  // segment or time since its start.
  let overlaySeq = 0;
  $effect(() => {
    const el = overlayEl;
    const list = chosen;
    const channel = overlayChannel;
    const mode = overlayX;
    const u = $units;
    if (!el) return;
    const svg = d3.select(el);
    const seq = ++overlaySeq;
    if (list.length === 0) {
      svg.selectAll("*").remove();
      return;
    }
    resolve(
      list.map((e) => ({
        kind: "streams" as const,
        activity: e.activity_id,
        channels: ["distance", channel] as Channel[],
        window: [Math.floor(e.start_s), Math.ceil(e.end_s)] as [number, number],
        max_points: 5000,
      })),
    )
      .then((results) => {
        if (seq !== overlaySeq) return;
        svg.selectAll("*").remove();
        const disp = channelDisplay(channel, u);
        const lines = results.flatMap((r, k) => {
          if (r.kind !== "streams") return [];
          const dist = r.series.find((s) => s.channel === "distance");
          const s = r.series.find((s) => s.channel === channel);
          if (!dist || !s) return [];
          const d0 = dist.y.find(Number.isFinite) ?? 0;
          const t0 = list[k].start_s;
          const pts = Array.from(s.y, (v, i) => [mode === "distance" ? dist.y[i] - d0 : s.x[i] - t0, disp.scale(v)] as [number, number]).filter(
            ([a, b]) => Number.isFinite(a) && Number.isFinite(b) && a >= 0,
          );
          return pts.length > 1 ? [{ effort: list[k], pts }] : [];
        });
        if (lines.length === 0) return;
        const w = Math.max(320, (el.parentElement?.clientWidth ?? 540) - 20);
        const h = 260;
        const m = { l: 48, r: 12, t: 10, b: 24 };
        svg.attr("width", w).attr("height", h);
        const all = lines.flatMap((l) => l.pts);
        const x = d3.scaleLinear().domain([0, d3.max(all, (p) => p[0]) ?? 1]).range([m.l, w - m.r]);
        const [lo, hi] = d3.extent(all, (p) => p[1]) as [number, number];
        const y = d3.scaleLinear().domain([channel === "alt" ? lo : Math.min(0, lo), hi]).nice().range([h - m.b, m.t]);
        const xFormat = (v: number) => (mode === "distance" ? distance(v, u, 1) : duration(v));
        svg.append("g").attr("transform", `translate(0,${h - m.b})`).call(d3.axisBottom(x).ticks(6).tickFormat((v) => xFormat(Number(v))));
        svg
          .append("g")
          .attr("transform", `translate(${m.l},0)`)
          .call(d3.axisLeft(y).ticks(5))
          .append("text")
          .attr("x", 4)
          .attr("y", m.t + 2)
          .attr("text-anchor", "start")
          .text(`${CHANNEL_LABELS[channel] ?? channel} (${disp.unit})`);
        for (const l of lines) {
          svg
            .append("path")
            .datum(l.pts)
            .attr("fill", "none")
            .attr("stroke", colourOf(l.effort))
            .attr("stroke-width", 1.4)
            .attr("stroke-opacity", 0.85)
            .attr("d", d3.line().x((p) => x(p[0])).y((p) => y(p[1])))
            .append("title")
            .text(`#${rankOf.get(l.effort.id)} ${l.effort.date} · ${duration(l.effort.elapsed_s)}`);
        }
      })
      .catch((e) => (error = errorMessage(e)));
  });

  async function rename() {
    if (!selected) return;
    const name = await askText("Segment name", selected.name);
    if (name) {
      await api.segmentsRename(selected.id, name);
      dataVersion.update((v) => v + 1);
    }
  }

  async function remove() {
    if (!selected || !(await askConfirm(`Delete the segment “${selected.name}” and its efforts?`, { action: "Delete", danger: true }))) return;
    await api.segmentsDelete(selected.id);
    selected = null;
    dataVersion.update((v) => v + 1);
  }
</script>

<div class="split">
  <aside class="panel">
    <ul>
      {#each segments as s (s.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <li class:selected={selected?.id === s.id} onclick={() => (selected = s)}>
          <b>{s.name}</b>
          <div class="muted">
            {SPORT_LABELS[s.sport]} · {distance(s.length_m, $units, 2)} · {s.avg_grade.toFixed(1)}% · {s.effort_count} efforts{s.best_s ? ` · best ${duration(s.best_s)}` : ""}
          </div>
        </li>
      {:else}
        <li class="muted">No segments yet. Brush a stretch on an activity's plot and choose “Create segment”.</li>
      {/each}
    </ul>
  </aside>
  <section class="main">
    {#if error}<p class="error">{error}</p>{/if}
    {#if selected}
      <div class="row">
        <h2 class="grow">{selected.name}</h2>
        <span class="muted">{distance(selected.length_m, $units, 2)} · ↑ {elevation(selected.gain_m, $units)} · {selected.avg_grade.toFixed(1)}%</span>
        <button onclick={rename}>Rename</button>
        <button onclick={() => api.segmentsRematch(selected!.id)}>Rematch</button>
        <button class="danger" onclick={remove}>Delete</button>
      </div>
      <div class="cols">
        <div class="map panel" bind:this={mapEl}></div>
        <div class="panel chart">
          <h4>Progression</h4>
          <svg bind:this={progressEl}></svg>
        </div>
      </div>
      <div class="panel">
        <div class="row filters">
          <h4 class="grow">Efforts <span class="muted">{shown.length} of {efforts.length} shown, {chosen.length} ticked</span></h4>
          <label>From <input type="date" bind:value={filter.from} /></label>
          <label>To <input type="date" bind:value={filter.to} /></label>
          <label>Fastest <input type="number" min="1" placeholder="all" bind:value={filter.top} /></label>
          <button onclick={() => tickAll(true)}>Tick all</button>
          <button onclick={() => tickAll(false)}>Untick all</button>
        </div>
        <div class="efforts">
          <table>
            <thead>
              <tr>
                <th></th><th>#</th><th>Date</th><th>Activity</th><th class="num">Time</th><th class="num">Gap</th><th class="num">Speed</th><th class="num">Power</th><th class="num">HR</th><th class="num">VAM</th>
              </tr>
            </thead>
            <tbody>
              {#each shown as e (e.id)}
                <tr>
                  <td>
                    <input type="checkbox" checked={!dropped.includes(e.id ?? -1)} onchange={() => toggle(e)} title="Show in the overlay" />
                    <span class="swatch" style:background={colourOf(e)}></span>
                  </td>
                  <td>{rankOf.get(e.id)}{e.elapsed_s === best ? " 🏆" : ""}</td>
                  <td>{e.date}</td>
                  <td><a href="#top" onclick={(ev) => { ev.preventDefault(); openActivity(e.activity_id); }}>{e.activity_name ?? "Activity"}</a></td>
                  <td class="num">{duration(e.elapsed_s)}</td>
                  <td class="num muted">{best !== null && e.elapsed_s > best ? `+${duration(e.elapsed_s - best)}` : "–"}</td>
                  <td class="num">{speed(e.avg_speed, $units, selected.sport)}</td>
                  <td class="num">{e.avg_power ? `${Math.round(e.avg_power)} W` : "–"}</td>
                  <td class="num">{e.avg_hr ? Math.round(e.avg_hr) : "–"}</td>
                  <td class="num">{e.vam ? Math.round(e.vam) : "–"}</td>
                </tr>
              {:else}
                <tr>
                  <td colspan="10" class="muted">
                    {efforts.length ? "No efforts match the filter." : "No efforts yet; matching runs in the background."}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </div>
      <div class="panel chart">
        <div class="row filters">
          <h4 class="grow">Overlay <span class="muted">of the ticked efforts</span></h4>
          <select bind:value={overlayChannel} title="Channel">
            {#each OVERLAY_CHANNELS as c (c)}<option value={c}>{CHANNEL_LABELS[c] ?? c}</option>{/each}
          </select>
          <select bind:value={overlayX} title="Along">
            <option value="distance">by distance</option>
            <option value="time">by time</option>
          </select>
        </div>
        <svg bind:this={overlayEl}></svg>
      </div>
    {:else}
      <p class="muted">Select a segment.</p>
    {/if}
  </section>
</div>

<style>
  .split {
    display: grid;
    grid-template-columns: 300px 1fr;
    gap: 8px;
    height: 100%;
    min-height: 0;
    padding: 8px;
  }
  aside {
    overflow: auto;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    cursor: pointer;
  }
  li.selected {
    background: var(--selection);
  }
  .main {
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  h2 {
    margin: 0;
    font-size: calc(17px * var(--font-scale, 1));
  }
  h4 {
    margin: 6px 8px;
  }
  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  .map {
    position: relative;
    height: 260px;
    overflow: hidden;
  }
  .chart {
    overflow: auto;
  }
  .filters {
    flex-wrap: wrap;
    padding-right: 8px;
  }
  .filters input[type="number"] {
    width: 5em;
  }
  .efforts {
    max-height: 360px;
    overflow: auto;
  }
  .swatch {
    display: inline-block;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    vertical-align: middle;
  }
</style>
