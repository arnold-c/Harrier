<script lang="ts">
  // Segments: the list, and for one segment its map, efforts (best first),
  // a progression chart coloured by season with personal bests marked, and
  // an overlay of two efforts' power and heart rate along the segment.
  import * as d3 from "d3";
  import { onDestroy } from "svelte";
  import type { Map as MapLibre } from "maplibre-gl";
  import { api, errorMessage, resolve } from "../../api/client";
  import type { Season, SegmentEffort, SegmentInfo } from "../../api/client";
  import { SPORT_LABELS, distance, duration, elevation, parseDate, speed } from "../../lib/format";
  import { openActivity } from "../../layout/context";
  import { askConfirm, askText } from "../../lib/ask";
  import { RouteLayer, createMap, mapStyle } from "../../map/maplibre";
  import { dataVersion, units } from "../../state/context";

  let segments = $state<SegmentInfo[]>([]);
  let selected = $state<SegmentInfo | null>(null);
  let efforts = $state<SegmentEffort[]>([]);
  let seasons = $state<Season[]>([]);
  let compare = $state<number[]>([]);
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

  $effect(() => {
    void $dataVersion;
    const id = selected?.id;
    compare = [];
    if (id === undefined) return;
    api.segmentsEfforts(id).then((e) => (efforts = e)).catch((e) => (error = errorMessage(e)));
  });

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

  // Overlay of two efforts along the segment.
  $effect(() => {
    if (!overlayEl) return;
    const chosen = compare.map((id) => efforts.find((e) => e.id === id)).filter((e): e is SegmentEffort => !!e);
    const svg = d3.select(overlayEl);
    svg.selectAll("*").remove();
    if (chosen.length === 0) return;
    resolve(
      chosen.map((e) => ({
        kind: "streams" as const,
        activity: e.activity_id,
        channels: ["distance", "power", "hr"],
        window: [Math.floor(e.start_s), Math.ceil(e.end_s)] as [number, number],
        max_points: 5000,
      })),
    ).then((results) => {
      const w = 520;
      const h = 220;
      const m = { l: 40, r: 40, t: 10, b: 22 };
      svg.attr("width", w).attr("height", h);
      const lines = results.flatMap((r, k) => {
        if (r.kind !== "streams") return [];
        const get = (c: string) => r.series.find((s) => s.channel === c);
        const dist = get("distance");
        if (!dist) return [];
        const d0 = dist.y.find(Number.isFinite) ?? 0;
        return (["power", "hr"] as const).flatMap((c) => {
          const s = get(c);
          if (!s) return [];
          const pts = Array.from(s.y, (v, i) => [dist.y[i] - d0, v] as [number, number]).filter(([a, b]) => Number.isFinite(a) && Number.isFinite(b));
          return [{ c, k, pts }];
        });
      });
      if (lines.length === 0) return;
      const x = d3.scaleLinear().domain([0, d3.max(lines.flatMap((l) => l.pts.map((p) => p[0]))) ?? 1]).range([m.l, w - m.r]);
      const yp = d3.scaleLinear().domain([0, d3.max(lines.filter((l) => l.c === "power").flatMap((l) => l.pts.map((p) => p[1]))) ?? 1]).nice().range([h - m.b, m.t]);
      const yh = d3.scaleLinear().domain(d3.extent(lines.filter((l) => l.c === "hr").flatMap((l) => l.pts.map((p) => p[1]))) as [number, number]).nice().range([h - m.b, m.t]);
      svg.append("g").attr("transform", `translate(0,${h - m.b})`).call(d3.axisBottom(x).ticks(5).tickFormat((v) => distance(Number(v), $units, 1)));
      svg.append("g").attr("transform", `translate(${m.l},0)`).call(d3.axisLeft(yp).ticks(4));
      svg.append("g").attr("transform", `translate(${w - m.r},0)`).call(d3.axisRight(yh).ticks(4));
      const colours = ["#2f6fb0", "#e15759"];
      for (const l of lines) {
        const y = l.c === "power" ? yp : yh;
        svg
          .append("path")
          .datum(l.pts)
          .attr("fill", "none")
          .attr("stroke", colours[l.k])
          .attr("stroke-dasharray", l.c === "hr" ? "4 2" : null)
          .attr("d", d3.line().x((p) => x(p[0])).y((p) => y(p[1])));
      }
    });
  });

  function toggleCompare(id: number) {
    compare = compare.includes(id) ? compare.filter((x) => x !== id) : [...compare.slice(-1), id];
  }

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
      <div class="cols">
        <div class="panel">
          <h4>Efforts</h4>
          <table>
            <thead><tr><th></th><th>#</th><th>Date</th><th class="num">Time</th><th class="num">Speed</th><th class="num">Power</th><th class="num">HR</th><th class="num">VAM</th></tr></thead>
            <tbody>
              {#each efforts as e, i (e.id)}
                <tr>
                  <td><input type="checkbox" checked={compare.includes(e.id!)} onchange={() => toggleCompare(e.id!)} title="Compare" /></td>
                  <td>{i + 1}{e.elapsed_s === best ? " 🏆" : ""}</td>
                  <td><a href="#top" onclick={(ev) => { ev.preventDefault(); openActivity(e.activity_id); }}>{e.date}</a></td>
                  <td class="num">{duration(e.elapsed_s)}</td>
                  <td class="num">{speed(e.avg_speed, $units, selected.sport)}</td>
                  <td class="num">{e.avg_power ? `${Math.round(e.avg_power)} W` : "–"}</td>
                  <td class="num">{e.avg_hr ? Math.round(e.avg_hr) : "–"}</td>
                  <td class="num">{e.vam ? Math.round(e.vam) : "–"}</td>
                </tr>
              {:else}
                <tr><td colspan="8" class="muted">No efforts yet; matching runs in the background.</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
        <div class="panel chart">
          <h4>Compare efforts <span class="muted">(tick two; power solid, HR dashed)</span></h4>
          <svg bind:this={overlayEl}></svg>
        </div>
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
</style>
