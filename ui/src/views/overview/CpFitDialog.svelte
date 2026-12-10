<script lang="ts">
  // Fit critical power: choose sport, data source, model and window; review
  // the efforts (click to exclude); fit; save CP and W′ as dated thresholds;
  // propose zones from the fit and save them after editing.
  import * as d3 from "d3";
  import { api, errorMessage } from "../../api/client";
  import type { CpFitRequest, CpModel, CpSource, Effort, SavedCpFit, Sport, ThresholdKind, ZoneSet, ZoneTemplate } from "../../api/client";
  import { boundValue, isFixed, refLabel } from "../../lib/zone-rules";
  import type { Where } from "../../lib/zone-rules";
  import { askConfirm } from "../../lib/ask";
  import { duration } from "../../lib/format";
  import { bumpData, range, seasonId } from "../../state/context";

  let { onclose }: { onclose: () => void } = $props();

  let sport = $state<Sport>("bike");
  let subSport = $state("");
  let source = $state<CpSource>("all");
  let model = $state<CpModel>("extended");
  let windowMin = $state(0.05);
  let windowMax = $state(60);
  let efforts = $state<Effort[]>([]);
  let fit = $state<SavedCpFit | null>(null);
  let error = $state<string | null>(null);
  let validFrom = $state("");
  let templates = $state<ZoneTemplate[]>([]);
  let proposal = $state<ZoneSet | null>(null);

  /** The fit's CP and W′ as thresholds, to show proposed bounds in W. */
  const fitWhere = $derived<Where | null>(
    fit
      ? {
          thresholds: ([["cp", fit.fit.cp], ["w_prime", fit.fit.w_prime]] as [ThresholdKind, number][]).map(([kind, value]) => ({
            id: null,
            sport: null,
            sub_sport: null,
            kind,
            value,
            valid_from: "0000-01-01",
            source: "fit",
          })),
          sport: null,
          sub: null,
          date: "9999-12-31",
        }
      : null,
  );
  let saved = $state<string | null>(null);
  let plot: SVGSVGElement | undefined = $state();
  let history = $state<SavedCpFit[]>([]);

  async function loadHistory() {
    try {
      history = await api.cpFits(null);
    } catch (e) {
      error = errorMessage(e);
    }
  }
  loadHistory();

  /** Shows a saved fit with the settings it was made with, ready to refit. */
  async function openFit(f: SavedCpFit) {
    const r = f.request;
    sport = r.sport;
    subSport = r.sub_sport ?? "";
    source = r.source;
    model = r.model;
    windowMin = r.window_min_s / 60;
    windowMax = r.window_max_s / 60;
    efforts = f.fit.efforts;
    fit = f;
    proposal = null;
    saved = null;
    validFrom =
      f.fit.efforts
        .filter((e) => !e.excluded && e.date)
        .map((e) => e.date!)
        .sort()[0] || $range.from;
    const family = sport === "run" ? "run" : "bike";
    templates = (await api.zoneTemplates()).filter((t) => t.kind === "power" && t.sport === family);
  }

  async function deleteFit(f: SavedCpFit) {
    if (!(await askConfirm(`Delete the ${f.sport} fit from ${fitDate(f)}? Thresholds saved from it are kept.`, { action: "Delete", danger: true }))) return;
    try {
      await api.cpFitsDelete(f.id);
      if (fit?.id === f.id) fit = null;
      await loadHistory();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const fitDate = (f: SavedCpFit) => new Date(f.created_at * 1000).toLocaleDateString();

  function request(): CpFitRequest {
    return {
      sport,
      sub_sport: subSport.trim() || null,
      season_id: $seasonId,
      from: $range.from,
      to: $range.to,
      source,
      model,
      window_min_s: windowMin * 60,
      window_max_s: windowMax * 60,
      excluded: efforts.filter((e) => e.excluded).map((e) => e.key),
    };
  }

  async function findEfforts() {
    fit = null;
    proposal = null;
    try {
      efforts = await api.cpEfforts({ ...request(), excluded: [] });
      error = efforts.length === 0 ? "No efforts in this window. Widen the range or mark test intervals." : null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function runFit() {
    try {
      fit = await api.fitCp(request());
      efforts = fit.fit.efforts;
      await loadHistory();
      validFrom =
        fit.fit.efforts
          .filter((e) => !e.excluded && e.date)
          .map((e) => e.date!)
          .sort()[0] || $range.from;
      // Running uses the Stryd-style run template; other sports the bike one.
      const family = sport === "run" ? "run" : "bike";
      templates = (await api.zoneTemplates()).filter((t) => t.kind === "power" && t.sport === family);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveThresholds() {
    if (!fit) return;
    try {
      const t = await api.cpSaveThresholds(fit.id, validFrom || null);
      saved = `Saved CP ${Math.round(t[0].value)} W and W′ ${(t[1].value / 1000).toFixed(1)} kJ from ${t[0].valid_from}.`;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function propose(template: string) {
    if (!fit) return;
    try {
      proposal = await api.zoneSetsPropose(template, fit.id, validFrom || $range.to);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveZones() {
    if (!proposal) return;
    try {
      await api.zoneSetsUpsert(proposal);
      saved = `Saved ${proposal.names.length} power zones from ${proposal.valid_from}.`;
      proposal = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // Effort points and the model curve.
  $effect(() => {
    if (!plot) return;
    const w = 460;
    const h = 220;
    const m = { l: 44, r: 10, t: 10, b: 24 };
    const svg = d3.select(plot).attr("width", w).attr("height", h);
    svg.selectAll("*").remove();
    if (efforts.length === 0) return;
    const minDur = Math.min(d3.min(efforts, (e) => e.duration_s) ?? 60, model === "two_param" ? 60 : 5);
    const maxDur = Math.max(3600, d3.max(efforts, (e) => e.duration_s) ?? 3600);
    const curve = fit?.fit.curve.filter(([t]) => t >= minDur * 0.9 && t <= maxDur) ?? [];
    const x = d3.scaleLog().domain([Math.max(1, minDur), maxDur]).range([m.l, w - m.r]);
    const ys = [...efforts.map((e) => e.power), ...curve.map((c) => c[1])];
    const y = d3.scaleLinear().domain([0, (d3.max(ys) ?? 1) * 1.1]).nice().range([h - m.b, m.t]);
    const ticks = minDur < 60 ? [1, 5, 15, 60, 180, 600, 1200, 3600].filter((t) => t >= minDur && t <= maxDur) : [60, 180, 300, 600, 1200, 2400, 3600];
    svg.append("g").attr("transform", `translate(0,${h - m.b})`).call(d3.axisBottom(x).tickValues(ticks).tickFormat((t) => duration(Number(t))));
    svg.append("g").attr("transform", `translate(${m.l},0)`).call(d3.axisLeft(y).ticks(5));
    if (curve.length) {
      svg.append("path").datum(curve).attr("fill", "none").attr("stroke", "var(--tsb)").attr("stroke-width", 2).attr("d", d3.line<[number, number]>().x((p) => x(p[0])).y((p) => y(p[1])));
    }
    svg
      .selectAll("circle")
      .data(efforts)
      .join("circle")
      .attr("cx", (e) => x(e.duration_s))
      .attr("cy", (e) => y(e.power))
      .attr("r", 5)
      .attr("fill", (e) => (e.excluded ? "none" : "var(--accent)"))
      .attr("stroke", "var(--accent)")
      .style("cursor", "pointer")
      .on("click", (_ev, e) => toggle(e.key));
  });

  function toggle(key: string) {
    efforts = efforts.map((e) => (e.key === key ? { ...e, excluded: !e.excluded } : e));
  }
</script>

<div class="modal-backdrop">
  <div class="modal cp">
    <div class="row"><h3 class="grow">Fit critical power</h3><button onclick={onclose}>Close</button></div>
    {#if history.length}
      <details>
        <summary>Previous fits ({history.length})</summary>
        <table>
          <thead><tr><th>Made</th><th>Sport</th><th class="num">CP</th><th class="num">W′</th><th>Model</th><th>Efforts</th><th>Range</th><th></th></tr></thead>
          <tbody>
            {#each history as f (f.id)}
              <tr class:current={fit?.id === f.id}>
                <td>{fitDate(f)}</td>
                <td>{f.sport}{f.sub_sport ? ` · ${f.sub_sport}` : ""}</td>
                <td class="num">{Math.round(f.fit.cp)} W</td>
                <td class="num">{(f.fit.w_prime / 1000).toFixed(1)} kJ</td>
                <td>{f.request.model === "extended" ? "eCP" : f.request.model === "two_param" ? "2-param" : "3-param"}</td>
                <td>{f.request.source === "all" ? "best efforts" : "tests"}</td>
                <td class="muted">{f.request.from ?? "…"} – {f.request.to ?? "…"}</td>
                <td><button onclick={() => openFit(f)}>Open</button> <button class="danger" onclick={() => deleteFit(f)}>Delete</button></td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p class="muted">Open a fit to see it, save it as a threshold, propose zones, or change the settings and fit again (a new fit is kept alongside).</p>
      </details>
    {/if}
    <p class="muted">Range: {$range.from} to {$range.to}</p>
    <div class="grid">
      <label>Sport
        <select bind:value={sport}>
          <option value="bike">Bike power</option>
          <option value="run">Run power</option>
          <option value="ski">Ski power</option>
          <option value="row">Row power</option>
        </select>
      </label>
      <label>Sub-sport <input bind:value={subSport} placeholder="any" /></label>
      <label>Efforts
        <select bind:value={source}>
          <option value="all">Best efforts from all activities</option>
          <option value="tests">Test intervals only</option>
        </select>
      </label>
      <label>Model
        <select
          bind:value={model}
          onchange={() => {
            if (model === "extended") {
              if (windowMin >= 1) windowMin = 0.05;
              if (windowMax < 40) windowMax = 60;
            } else if (model === "three_param") {
              if (windowMin >= 1) windowMin = 0.05;
            } else if (model === "two_param") {
              if (windowMin < 1) windowMin = 2;
              if (windowMax > 30) windowMax = 20;
            }
            if (efforts.length > 0) void findEfforts();
          }}
        >
          <option value="extended">Extended CP (eCP, robust)</option>
          <option value="three_param">3-parameter (Morton)</option>
          <option value="two_param">2-parameter</option>
        </select>
      </label>
      <label>Window <span><input type="number" min="0" step="0.05" bind:value={windowMin} style="width:64px" /> to <input type="number" min="1" bind:value={windowMax} style="width:60px" /> min</span></label>
    </div>
    <div class="row"><button onclick={findEfforts}>Find efforts</button>{#if efforts.length}<button class="primary" onclick={runFit}>Fit</button>{/if}</div>
    {#if error}<p class="error">{error}</p>{/if}

    {#if efforts.length}
      <svg bind:this={plot}></svg>
      <p class="muted">Click a point (or untick a row) to leave it out.</p>
      <table>
        <thead><tr><th>Use</th><th class="num">Duration</th><th class="num">Power</th><th>Date</th></tr></thead>
        <tbody>
          {#each efforts as e (e.key)}
            <tr>
              <td><input type="checkbox" checked={!e.excluded} onchange={() => toggle(e.key)} /></td>
              <td class="num">{duration(e.duration_s)}</td>
              <td class="num">{Math.round(e.power)} W</td>
              <td>{e.date ?? "–"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}

    {#if fit}
      {@const f = fit.fit}
      <h4>Result</h4>
      <p>
        <b>CP {Math.round(f.cp)} W</b>{#if f.cp_se} ± {f.cp_se.toFixed(1)}{/if} ·
        <b>W′ {(f.w_prime / 1000).toFixed(1)} kJ</b>{#if f.w_prime_se} ± {(f.w_prime_se / 1000).toFixed(1)}{/if}
        {#if f.pmax} · Pmax {Math.round(f.pmax)} W{/if}
        {#if f.aerobic_decay != null && f.aerobic_decay > 0.1} · Decay {f.aerobic_decay.toFixed(1)} W/ln(t){/if}
        · R² {f.r2.toFixed(3)} · SEE {f.see.toFixed(1)} W
      </p>
      {#each f.warnings as w (w)}<p class="error">⚠ {w}</p>{/each}
      <div class="row">
        <label>Valid from <input type="date" bind:value={validFrom} /></label>
        <button class="primary" onclick={saveThresholds}>Save as threshold</button>
        <select onchange={(e) => propose((e.target as HTMLSelectElement).value)}>
          <option value="">Propose zones…</option>
          {#each templates as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
        </select>
      </div>
    {/if}

    {#if proposal}
      <h4>Proposed zones (CP = {fit ? Math.round(fit.fit.cp) : "?"} W)</h4>
      <table>
        <thead><tr><th>Name</th><th class="num">From</th><th class="num">W</th></tr></thead>
        <tbody>
          {#each proposal.bounds as b, i (i)}
            {@const value = fitWhere ? boundValue(b, fitWhere) : null}
            <tr>
              <td><input bind:value={proposal.names[i]} /></td>
              <td class="num">
                {#if isFixed(b)}{b.value} W{:else}<input type="number" style="width:70px" bind:value={b.percent} /> % {refLabel(b.of)}{/if}
              </td>
              <td class="num">{value === null ? "–" : Math.round(value)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      <div class="row"><span class="grow"></span><button onclick={() => (proposal = null)}>Discard</button><button class="primary" onclick={saveZones}>Save zones</button></div>
    {/if}
    {#if saved}<p class="muted">{saved}</p>{/if}
  </div>
</div>

<style>
  .cp {
    width: 560px;
  }
  tr.current {
    background: var(--selection);
  }
  details {
    margin-bottom: 8px;
  }
  .grid {
    display: grid;
    gap: 6px;
    margin-bottom: 8px;
  }
  .grid label {
    display: grid;
    grid-template-columns: 90px 1fr;
    align-items: center;
    gap: 8px;
  }
</style>
