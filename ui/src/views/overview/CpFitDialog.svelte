<script lang="ts">
  // Fit critical power: choose timeframe/season, sport, data source, model and window;
  // review the efforts (click to exclude); fit; save CP and W′ as dated thresholds;
  // propose zones from the fit and save them after editing.
  import * as d3 from "d3";
  import { onDestroy } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type {
    CpFitRequest,
    CpModel,
    CpSource,
    Effort,
    SavedCpFit,
    Season,
    Sport,
    Threshold,
    ThresholdKind,
    ZoneSet,
    ZoneTemplate,
  } from "../../api/client";
  import { boundValue, isFixed, refLabel } from "../../lib/zone-rules";
  import type { Where } from "../../lib/zone-rules";
  import { askConfirm } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { CP_MODEL_COLOURS, CP_MODEL_LABELS, isGcSource } from "../../lib/cp-timeline";
  import { duration } from "../../lib/format";
  import { flattenSeasonTree } from "../../lib/seasons";
  import { bindings, shortcutHint } from "../../app/actions";
  import { ROLLING, bumpData, cpDefaultAnchor, current, range, rolling, seasonId, seasonsReversed } from "../../state/context";
  import type { CpAnchor } from "../../state/context";
  import { backLabel, canGoBack, canGoForward, forwardLabel, goBack, goForward } from "../../state/history";

  let {
    onclose,
    initialFit = null,
    onopentimeline,
    onselectfit,
  }: {
    onclose: () => void;
    initialFit?: SavedCpFit | null;
    onopentimeline?: (sport: Sport) => void;
    onselectfit?: (fit: SavedCpFit) => void;
  } = $props();

  let sport = $state<Sport>("bike");
  let subSport = $state("");
  let source = $state<CpSource>("all");
  let model = $state<CpModel>("extended");
  let windowMin = $state(0.05);
  let windowMax = $state(60);

  // Local timeframe / season selector so multiple fits across different seasons
  // or date windows can be created in one session without closing the dialog.
  const initialRange = current(range);
  const initialSeason = current(seasonId);
  let seasons = $state<Season[]>([]);
  let selectedSeasonId = $state<number | null>(initialSeason);
  let fromDate = $state<string>(initialRange.from);
  let toDate = $state<string>(initialRange.to);
  let timeframeKey = $state<string>(initialSeason !== null ? `season:${initialSeason}` : "custom");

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
          thresholds: (
            [
              ["cp", fit.fit.cp],
              ["w_prime", fit.fit.w_prime],
            ] as [ThresholdKind, number][]
          ).map(([kind, value]) => ({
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
  let thresholds = $state<Threshold[]>([]);
  let useForLoad = $state(true);
  let fitIsSaved = $state(false);
  // Cached draft fit IDs created during this dialog session; any that are never
  // saved are cleaned up on close so they never clutter "Previous fits".
  const draftFitIds = new Set<number>();

  async function cleanupDrafts() {
    const ids = [...draftFitIds];
    draftFitIds.clear();
    await Promise.allSettled(ids.map((id) => api.cpFitsDelete(id)));
  }

  onDestroy(() => {
    void cleanupDrafts();
  });

  let closing = false;
  async function closeDialog() {
    if (closing) return;
    closing = true;
    await cleanupDrafts();
    onclose();
  }

  async function openTimeline() {
    await cleanupDrafts();
    onopentimeline?.(sport);
  }

  async function selectHistoryFit(f: SavedCpFit) {
    if (onselectfit && f.id !== initialFit?.id) {
      await cleanupDrafts();
      onselectfit(f);
    } else {
      await openFit(f);
    }
  }

  async function loadHistory() {
    try {
      const [h, t] = await Promise.all([api.cpFits(null), api.thresholdsList()]);
      history = h;
      thresholds = t;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const activeThresholdByFit = $derived.by(() => {
    const map = new Map<number, Threshold>();
    for (const t of thresholds) {
      if (t.kind === "cp" && t.source.startsWith("cp_fit:")) {
        const id = Number(t.source.slice("cp_fit:".length));
        if (Number.isFinite(id)) map.set(id, t);
      }
    }
    return map;
  });

  const manualCpThresholds = $derived(
    thresholds
      .filter((t) => t.kind === "cp" && !t.source.startsWith("cp_fit:"))
      .sort((a, b) => b.valid_from.localeCompare(a.valid_from)),
  );

  async function deleteManualThreshold(t: Threshold) {
    const label = isGcSource(t.source) ? "GC" : "manual";
    if (!t.id || !(await askConfirm(`Delete ${label} CP ${Math.round(t.value)} W from ${t.valid_from}?`, { action: "Delete", danger: true }))) {
      return;
    }
    try {
      await api.thresholdsDelete(t.id);
      await loadHistory();
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function loadSeasons() {
    try {
      seasons = await api.seasonsList();
    } catch {
      seasons = [];
    }
  }

  loadHistory().then(() => {
    if (initialFit) void openFit(initialFit);
  });
  loadSeasons();

  function applyTimeframe(key: string) {
    timeframeKey = key;
    if (key.startsWith("rolling:")) {
      const rKey = key.slice("rolling:".length);
      const r = rolling(rKey);
      selectedSeasonId = null;
      fromDate = r.range.from;
      toDate = r.range.to;
    } else if (key.startsWith("season:")) {
      const id = Number(key.slice("season:".length));
      const s = seasons.find((x) => x.id === id);
      if (s) {
        selectedSeasonId = s.id;
        fromDate = s.start_date;
        toDate = s.end_date;
      }
    } else {
      selectedSeasonId = null;
    }
    if (efforts.length > 0) void findEfforts();
  }

  function onDateEdited() {
    selectedSeasonId = null;
    timeframeKey = "custom";
    if (efforts.length > 0) void findEfforts();
  }

  function defaultAnchorDate(effList: Effort[], anchor: CpAnchor = current(cpDefaultAnchor)): string {
    const dates = effList
      .filter((e) => !e.excluded && e.date)
      .map((e) => e.date!)
      .sort();
    if (anchor === "end") {
      return toDate || dates[dates.length - 1] || fromDate;
    }
    return fromDate && fromDate !== "2000-01-01" ? fromDate : dates[0] || fromDate;
  }

  /** Shows a saved fit with the settings it was made with, ready to refit. */
  async function openFit(f: SavedCpFit) {
    const r = f.request;
    sport = r.sport;
    subSport = r.sub_sport ?? "";
    source = r.source;
    model = r.model;
    windowMin = r.window_min_s / 60;
    windowMax = r.window_max_s / 60;
    selectedSeasonId = r.season_id ?? null;
    if (r.from) fromDate = r.from;
    if (r.to) toDate = r.to;
    timeframeKey = selectedSeasonId !== null ? `season:${selectedSeasonId}` : "custom";
    efforts = f.fit.efforts;
    fit = f;
    fitIsSaved = true;
    proposal = null;
    saved = null;
    validFrom = activeThresholdByFit.get(f.id)?.valid_from ?? defaultAnchorDate(f.fit.efforts);
    const family = sport === "run" ? "run" : "bike";
    templates = (await api.zoneTemplates()).filter((t) => t.kind === "power" && t.sport === family);
  }

  async function deleteFit(f: SavedCpFit) {
    if (
      !(await askConfirm(`Delete the ${f.sport} fit from ${fitDate(f)}? Thresholds saved from it are kept.`, {
        action: "Delete",
        danger: true,
      }))
    ) {
      return;
    }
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
      season_id: selectedSeasonId,
      from: fromDate || null,
      to: toDate || null,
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
      draftFitIds.add(fit.id);
      fitIsSaved = false;
      saved = null;
      efforts = fit.fit.efforts;
      validFrom = defaultAnchorDate(fit.fit.efforts);
      // Running uses the Stryd-style run template; other sports the bike one.
      const family = sport === "run" ? "run" : "bike";
      templates = (await api.zoneTemplates()).filter((t) => t.kind === "power" && t.sport === family);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveCurrentFit() {
    if (!fit) return;
    try {
      if (useForLoad) {
        const t = await api.cpSaveThresholds(fit.id, validFrom || null);
        draftFitIds.delete(fit.id);
        fitIsSaved = true;
        await loadHistory();
        saved = `Saved fit and activated CP ${Math.round(t[0].value)} W / W′ ${(t[1].value / 1000).toFixed(1)} kJ for load calculations from ${t[0].valid_from}.`;
      } else {
        await api.cpSaveFit(fit.id);
        draftFitIds.delete(fit.id);
        fitIsSaved = true;
        await loadHistory();
        saved = `Saved exploratory fit (CP ${Math.round(fit.fit.cp)} W, W′ ${(fit.fit.w_prime / 1000).toFixed(1)} kJ) without changing load thresholds.`;
      }
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function propose(template: string) {
    if (!fit || !template) return;
    try {
      proposal = await api.zoneSetsPropose(template, fit.id, validFrom || toDate);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveZones() {
    if (!proposal) return;
    try {
      await api.zoneSetsUpsert(proposal);
      if (fit) {
        draftFitIds.delete(fit.id);
        fitIsSaved = true;
        await loadHistory();
      }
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
    const w = 620;
    const h = 300;
    const m = { l: 52, r: 16, t: 14, b: 30 };
    const svg = d3.select(plot).attr("viewBox", `0 0 ${w} ${h}`).attr("width", "100%").style("max-height", "320px");
    svg.selectAll("*").remove();
    if (efforts.length === 0) return;
    const minDur = Math.min(d3.min(efforts, (e) => e.duration_s) ?? 60, model === "two_param" ? 60 : 5);
    const maxDur = Math.max(3600, d3.max(efforts, (e) => e.duration_s) ?? 3600);
    const curve = fit?.fit.curve.filter(([t]) => t >= minDur * 0.9 && t <= maxDur) ?? [];
    const x = d3.scaleLog().domain([Math.max(1, minDur), maxDur]).range([m.l, w - m.r]);
    const ys = [...efforts.map((e) => e.power), ...curve.map((c) => c[1])];
    const y = d3
      .scaleLinear()
      .domain([0, (d3.max(ys) ?? 1) * 1.08])
      .nice()
      .range([h - m.b, m.t]);
    const candidateTicks =
      minDur < 60
        ? [1, 5, 15, 30, 60, 180, 300, 600, 1200, 1800, 3600, 7200]
        : [60, 180, 300, 600, 1200, 1800, 2400, 3600, 7200];
    const ticks = candidateTicks.filter((t) => t >= minDur && t <= maxDur);

    svg
      .append("g")
      .attr("class", "grid")
      .attr("transform", `translate(${m.l},0)`)
      .call(
        d3
          .axisLeft(y)
          .ticks(6)
          .tickSize(-(w - m.l - m.r))
          .tickFormat(() => ""),
      );
    svg
      .append("g")
      .attr("transform", `translate(0,${h - m.b})`)
      .call(
        d3
          .axisBottom(x)
          .tickValues(ticks)
          .tickFormat((t) => duration(Number(t))),
      );
    svg
      .append("g")
      .attr("transform", `translate(${m.l},0)`)
      .call(d3.axisLeft(y).ticks(6).tickFormat((v) => `${v} W`));

    if (fit) {
      svg
        .append("line")
        .attr("x1", m.l)
        .attr("x2", w - m.r)
        .attr("y1", y(fit.fit.cp))
        .attr("y2", y(fit.fit.cp))
        .attr("stroke", "var(--muted)")
        .attr("stroke-dasharray", "4 3")
        .attr("stroke-opacity", 0.6);
      svg
        .append("text")
        .attr("x", w - m.r - 4)
        .attr("y", y(fit.fit.cp) - 4)
        .attr("text-anchor", "end")
        .attr("font-size", 11)
        .attr("fill", "var(--muted)")
        .text(`CP ${Math.round(fit.fit.cp)} W`);
    }

    if (curve.length) {
      svg
        .append("path")
        .datum(curve)
        .attr("fill", "none")
        .attr("stroke", "var(--tsb)")
        .attr("stroke-width", 2.2)
        .attr(
          "d",
          d3
            .line<[number, number]>()
            .x((p) => x(p[0]))
            .y((p) => y(p[1])),
        );
    }

    svg
      .selectAll("circle")
      .data(efforts)
      .join("circle")
      .attr("cx", (e) => x(e.duration_s))
      .attr("cy", (e) => y(e.power))
      .attr("r", 5.5)
      .attr("fill", (e) => (e.excluded ? "none" : "var(--accent)"))
      .attr("stroke", "var(--accent)")
      .attr("stroke-width", 1.5)
      .style("cursor", "pointer")
      .on("click", (_ev, e) => toggle(e.key))
      .append("title")
      .text(
        (e) =>
          `${duration(e.duration_s)}: ${Math.round(e.power)} W${e.date ? ` (${e.date})` : ""} — click to ${e.excluded ? "include" : "exclude"}`,
      );
  });

  function toggle(key: string) {
    efforts = efforts.map((e) => (e.key === key ? { ...e, excluded: !e.excluded } : e));
  }

  const seasonRows = $derived(flattenSeasonTree(seasons, { reverse: $seasonsReversed }));

  function seasonIndent(depth: number): string {
    return depth > 0 ? `${"\u00A0".repeat((depth - 1) * 2)}↳ ` : "";
  }
</script>

<div class="modal-backdrop" use:escapeClose={closeDialog}>
  <div class="modal cp">
    <div class="row">
      <div class="modal-nav">
        <button
          type="button"
          class="mini"
          onclick={goBack}
          disabled={!$canGoBack}
          title={$backLabel ? `Back to ${$backLabel}${shortcutHint($bindings, "nav-back")}` : `Back${shortcutHint($bindings, "nav-back")}`}
          aria-label="Back"
        >‹</button>
        <button
          type="button"
          class="mini"
          onclick={goForward}
          disabled={!$canGoForward}
          title={$forwardLabel ? `Forward to ${$forwardLabel}${shortcutHint($bindings, "nav-forward")}` : `Forward${shortcutHint($bindings, "nav-forward")}`}
          aria-label="Forward"
        >›</button>
      </div>
      <h3 class="grow">Fit critical power</h3>
      {#if onopentimeline}
        <button onclick={openTimeline}>CP timeline (Gantt)…</button>
      {/if}
      <button onclick={closeDialog}>Close</button>
    </div>

    {#if history.length || manualCpThresholds.length}
      <details>
        <summary>Previous fits &amp; manual CPs ({history.length + manualCpThresholds.length})</summary>
        <div class="history-wrap">
          <table>
            <thead>
              <tr>
                <th>Made / From</th>
                <th>Sport</th>
                <th class="num">CP</th>
                <th class="num">W′</th>
                <th class="num">Pmax</th>
                <th>Model</th>
                <th>Status</th>
                <th>Range</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {#each history as f (f.id)}
                {@const activeTh = activeThresholdByFit.get(f.id)}
                <tr class:current={fit?.id === f.id}>
                  <td>{fitDate(f)}</td>
                  <td>{f.sport}{f.sub_sport ? ` · ${f.sub_sport}` : ""}</td>
                  <td class="num">{Math.round(f.fit.cp)} W</td>
                  <td class="num">{(f.fit.w_prime / 1000).toFixed(1)} kJ</td>
                  <td class="num">{f.fit.pmax ? `${Math.round(f.fit.pmax)} W` : "–"}</td>
                  <td>
                    <span class="model-tag" style:border-color={CP_MODEL_COLOURS[f.request.model]}>
                      {CP_MODEL_LABELS[f.request.model]}
                    </span>
                  </td>
                  <td>
                    {#if activeTh}
                      <span class="active-tag">Active from {activeTh.valid_from}</span>
                    {:else}
                      <span class="muted">Exploratory</span>
                    {/if}
                  </td>
                  <td class="muted">{f.request.from ?? "…"} – {f.request.to ?? "…"}</td>
                  <td>
                    <button onclick={() => selectHistoryFit(f)}>Open</button>
                    <button class="danger" onclick={() => deleteFit(f)}>Delete</button>
                  </td>
                </tr>
              {/each}
              {#each manualCpThresholds as m (m.id ?? m.valid_from)}
                {@const isGc = isGcSource(m.source)}
                <tr>
                  <td>{m.valid_from}</td>
                  <td>{m.sport ?? "all"}{m.sub_sport ? ` · ${m.sub_sport}` : ""}</td>
                  <td class="num">{Math.round(m.value)} W</td>
                  <td class="num">–</td>
                  <td class="num">–</td>
                  <td>
                    <span
                      class="model-tag"
                      style:border-color={isGc ? CP_MODEL_COLOURS.gc : CP_MODEL_COLOURS.manual}
                    >{isGc ? CP_MODEL_LABELS.gc : CP_MODEL_LABELS.manual}</span>
                  </td>
                  <td><span class="active-tag">Active from {m.valid_from}</span></td>
                  <td class="muted">{isGc ? "GC import" : "manual threshold"}</td>
                  <td>
                    <button class="danger" onclick={() => deleteManualThreshold(m)}>Delete</button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        <div class="row">
          <p class="muted grow">
            Open a fit to inspect it or open <b>CP timeline (Gantt)</b> to choose which CP is active at each date.
          </p>
          {#if onopentimeline}
            <button onclick={openTimeline}>Open CP timeline…</button>
          {/if}
        </div>
      </details>
    {/if}

    <div class="controls-grid">
      <label>
        Timeframe
        <select value={timeframeKey} onchange={(e) => applyTimeframe((e.target as HTMLSelectElement).value)}>
          <option value="custom">Custom dates</option>
          <optgroup label="Rolling">
            {#each ROLLING as r (r.key)}
              <option value={`rolling:${r.key}`}>{r.name}</option>
            {/each}
          </optgroup>
          {#if seasonRows.length}
            <optgroup label="Seasons / blocks">
              {#each seasonRows as row (row.season.id)}
                <option value={`season:${row.season.id}`}>
                  {seasonIndent(row.depth)}{row.season.name} ({row.season.start_date} – {row.season.end_date})
                </option>
              {/each}
            </optgroup>
          {/if}
        </select>
      </label>

      <label>
        Date range
        <span class="inline-pair">
          <input type="date" bind:value={fromDate} onchange={onDateEdited} />
          <span>to</span>
          <input type="date" bind:value={toDate} onchange={onDateEdited} />
        </span>
      </label>

      <label>
        Sport
        <select bind:value={sport}>
          <option value="bike">Bike power</option>
          <option value="run">Run power</option>
          <option value="ski">Ski power</option>
          <option value="row">Row power</option>
        </select>
      </label>

      <label>Sub-sport <input bind:value={subSport} placeholder="any" /></label>

      <label>
        Efforts
        <select bind:value={source}>
          <option value="all">Best efforts from all activities</option>
          <option value="tests">Test intervals only</option>
        </select>
      </label>

      <label>
        Model
        <select
          bind:value={model}
          onchange={() => {
            if (model === "extended") {
              windowMin = 0.05;
              windowMax = 60;
            } else if (model === "three_param") {
              windowMin = 0.05;
              windowMax = 30;
            } else if (model === "two_param") {
              windowMin = 2;
              windowMax = 20;
            }
            if (efforts.length > 0) void findEfforts();
          }}
        >
          <option value="extended">Extended CP (eCP, robust)</option>
          <option value="three_param">3-parameter (Morton)</option>
          <option value="two_param">2-parameter</option>
        </select>
      </label>

      <label>
        Window (min)
        <span class="inline-pair">
          <input type="number" min="0" step="0.05" bind:value={windowMin} style="width:74px" />
          <span>to</span>
          <input type="number" min="1" bind:value={windowMax} style="width:74px" />
        </span>
      </label>

      <div class="row action-row">
        <button onclick={findEfforts}>Find efforts</button>
        {#if efforts.length}
          <button class="primary" onclick={runFit}>Fit</button>
        {/if}
      </div>
    </div>

    {#if error}<p class="error">{error}</p>{/if}

    {#if efforts.length}
      <div class="workspace">
        <div class="plot-col">
          <svg bind:this={plot}></svg>
          <p class="muted">Click a point (or untick a row) to exclude it from the fit.</p>

          {#if fit}
            {@const f = fit.fit}
            <div class="result-card">
              <div class="row">
                <h4 class="grow">Result</h4>
                {#if !fitIsSaved}
                  <span class="muted">Preview (not saved to Previous fits yet)</span>
                {/if}
              </div>
              <p class="metrics-line">
                <b>CP {Math.round(f.cp)} W</b>{#if f.cp_se} ± {f.cp_se.toFixed(1)}{/if} ·
                <b>W′ {(f.w_prime / 1000).toFixed(1)} kJ</b>{#if f.w_prime_se} ± {(f.w_prime_se / 1000).toFixed(1)}{/if}
                {#if f.pmax} · <b>Pmax {Math.round(f.pmax)} W</b>{/if}
                {#if f.aerobic_decay != null && f.aerobic_decay > 0.1} · Decay {f.aerobic_decay.toFixed(1)} W/ln(t){/if}
                · R² {f.r2.toFixed(3)} · SEE {f.see.toFixed(1)} W
              </p>
              {#each f.warnings as w (w)}<p class="error">⚠ {w}</p>{/each}
              <div class="row save-row">
                <label class="use-load-check" title="Commit this CP & W′ as your active threshold for TSS/PMC training load, power zones, and Mean-Max">
                  <input type="checkbox" bind:checked={useForLoad} />
                  Set as active CP (for load &amp; zones)
                </label>
                {#if useForLoad}
                  <label>from <input type="date" bind:value={validFrom} /></label>
                  <button
                    class="mini"
                    onclick={() => (validFrom = defaultAnchorDate(efforts, "start"))}
                    title="Align active date to the start of this fit's range"
                  >
                    Start
                  </button>
                  <button
                    class="mini"
                    onclick={() => (validFrom = defaultAnchorDate(efforts, "end"))}
                    title="Align active date to the end of this fit's range"
                  >
                    End
                  </button>
                {/if}
                <button class="primary" onclick={saveCurrentFit}>
                  {useForLoad ? "Save & activate CP" : "Save fit (exploratory)"}
                </button>
                <select onchange={(e) => propose((e.target as HTMLSelectElement).value)}>
                  <option value="">Propose zones…</option>
                  {#each templates as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
                </select>
              </div>
            </div>
          {/if}
        </div>

        <div class="efforts-col">
          <table>
            <thead>
              <tr><th>Use</th><th class="num">Duration</th><th class="num">Power</th><th>Date</th></tr>
            </thead>
            <tbody>
              {#each efforts as e (e.key)}
                <tr class:excluded={e.excluded}>
                  <td><input type="checkbox" checked={!e.excluded} onchange={() => toggle(e.key)} /></td>
                  <td class="num">{duration(e.duration_s)}</td>
                  <td class="num">{Math.round(e.power)} W</td>
                  <td>{e.date ?? "–"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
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
      <div class="row">
        <span class="grow"></span>
        <button onclick={() => (proposal = null)}>Discard</button>
        <button class="primary" onclick={saveZones}>Save zones</button>
      </div>
    {/if}
    {#if saved}<p class="muted">{saved}</p>{/if}
  </div>
</div>

<style>
  .cp {
    width: min(1120px, 94vw);
    max-width: 94vw;
    max-height: 92vh;
    overflow-y: auto;
  }
  .modal-nav {
    display: flex;
    gap: 2px;
  }
  .modal-nav button {
    font-size: calc(15px * var(--font-scale, 1));
    line-height: 1;
    padding: 2px 7px;
  }
  .history-wrap {
    max-height: 220px;
    overflow: auto;
    margin: 6px 0;
  }
  tr.current {
    background: var(--selection);
  }
  tr.excluded {
    opacity: 0.45;
  }
  details {
    margin-bottom: 10px;
  }
  .controls-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px 16px;
    margin-bottom: 10px;
    align-items: center;
  }
  .controls-grid label {
    display: grid;
    grid-template-columns: 100px 1fr;
    align-items: center;
    gap: 8px;
  }
  .inline-pair {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .action-row {
    justify-content: flex-end;
    gap: 8px;
  }
  .workspace {
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(240px, 1fr);
    gap: 16px;
    align-items: start;
    margin-top: 8px;
  }
  .efforts-col {
    max-height: 400px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 4px 6px;
  }
  .result-card {
    margin-top: 10px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .result-card h4 {
    margin: 0 0 6px;
  }
  .metrics-line {
    margin: 0 0 8px;
  }
  .save-row {
    gap: 8px;
    flex-wrap: wrap;
    align-items: center;
  }
  .use-load-check {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 500;
  }
  .model-tag {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .active-tag {
    font-size: 11px;
    color: #59a14f;
    font-weight: 600;
  }
  @media (max-width: 820px) {
    .controls-grid,
    .workspace {
      grid-template-columns: 1fr;
    }
  }
</style>
