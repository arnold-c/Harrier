<script lang="ts">
  // Gantt timeline for choosing which CP fit or manual CP threshold is active
  // (used for training load & zones) across time. Accessible from both Athlete
  // settings -> Thresholds and the Fit CP dialog.
  import * as d3 from "d3";
  import { api, errorMessage } from "../../api/client";
  import type { SavedCpFit, Sport, Threshold } from "../../api/bindings";
  import { askConfirm } from "../../lib/ask";
  import {
    CP_MODEL_COLOURS,
    CP_MODEL_LABELS,
    buildCpTimeline,
    type CpTimelineEntry,
  } from "../../lib/cp-timeline";
  import { isoDate, parseDate } from "../../lib/format";
  import { bumpData, dataVersion } from "../../state/context";

  let {
    initialSport = "bike",
    onclose,
    onopenfit,
  }: {
    initialSport?: Sport;
    onclose: () => void;
    onopenfit?: (fit: SavedCpFit) => void;
  } = $props();

  let selectedSport = $state<Sport | null>(null);
  const sport = $derived<Sport>(selectedSport ?? initialSport);
  let fits = $state<SavedCpFit[]>([]);
  let thresholds = $state<Threshold[]>([]);
  let error = $state<string | null>(null);
  let statusMsg = $state<string | null>(null);
  let activationDates = $state<Record<string, string>>({});

  async function load() {
    try {
      const [f, t] = await Promise.all([api.cpFits(null), api.thresholdsList()]);
      fits = f;
      thresholds = t;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    void load();
  });

  const today = isoDate(new Date());
  const timeline = $derived(buildCpTimeline(fits, thresholds, sport, today));
  const activeSchedule = $derived(timeline.activeSchedule);
  const entries = $derived(timeline.entries);

  function dateFor(entry: CpTimelineEntry): string {
    return activationDates[entry.key] ?? entry.activeFrom ?? entry.dataFrom;
  }

  function setDateFor(key: string, val: string) {
    activationDates = { ...activationDates, [key]: val };
  }

  async function activateEntry(entry: CpTimelineEntry, overrideDate?: string) {
    const validFrom = overrideDate ?? dateFor(entry);
    if (!validFrom) return;
    try {
      // If moving an already-active entry to a different date, remove its old threshold rows first.
      if (entry.thresholdId !== null) {
        await api.thresholdsDelete(entry.thresholdId);
      }
      if (entry.wPrimeThresholdId !== null) {
        await api.thresholdsDelete(entry.wPrimeThresholdId);
      }

      // Remove any other CP/W′ threshold on the exact same target date & sport so this entry cleanly supersedes it.
      const sameDate = thresholds.filter(
        (t) =>
          (t.kind === "cp" || t.kind === "w_prime") &&
          (t.sport === sport || t.sport === null) &&
          t.valid_from === validFrom &&
          t.id !== null &&
          t.id !== entry.thresholdId &&
          t.id !== entry.wPrimeThresholdId,
      );
      for (const old of sameDate) {
        if (old.id !== null) await api.thresholdsDelete(old.id);
      }

      if (entry.fitId !== null) {
        await api.cpSaveThresholds(entry.fitId, validFrom);
      } else {
        await api.thresholdsUpsert({
          id: null,
          sport,
          sub_sport: entry.subSport,
          kind: "cp",
          value: entry.cp,
          valid_from: validFrom,
          source: "manual",
        });
        if (entry.wPrime !== null && entry.wPrime > 0) {
          await api.thresholdsUpsert({
            id: null,
            sport,
            sub_sport: entry.subSport,
            kind: "w_prime",
            value: entry.wPrime,
            valid_from: validFrom,
            source: "manual",
          });
        }
      }
      const nextDates = { ...activationDates };
      delete nextDates[entry.key];
      activationDates = nextDates;
      statusMsg = `Set ${CP_MODEL_LABELS[entry.model]} CP ${Math.round(entry.cp)} W active from ${validFrom}.`;
      bumpData();
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function deactivateEntry(entry: CpTimelineEntry) {
    if (entry.thresholdId === null) return;
    if (
      !(await askConfirm(
        entry.fitId !== null
          ? `Stop using ${CP_MODEL_LABELS[entry.model]} CP ${Math.round(entry.cp)} W (from ${entry.activeFrom}) for load calculations? The saved fit itself is kept.`
          : `Delete manual CP threshold ${Math.round(entry.cp)} W from ${entry.activeFrom}?`,
        { action: entry.fitId !== null ? "Deactivate" : "Delete", danger: true },
      ))
    ) {
      return;
    }
    try {
      await api.thresholdsDelete(entry.thresholdId);
      if (entry.wPrimeThresholdId !== null) {
        await api.thresholdsDelete(entry.wPrimeThresholdId);
      }
      statusMsg = `Removed active CP threshold from ${entry.activeFrom}.`;
      bumpData();
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function deleteExploratoryFit(entry: CpTimelineEntry) {
    if (entry.fitId === null) return;
    if (
      !(await askConfirm(
        `Delete the exploratory ${CP_MODEL_LABELS[entry.model]} fit (CP ${Math.round(entry.cp)} W, ${entry.dataFrom} – ${entry.dataTo})?`,
        { action: "Delete", danger: true },
      ))
    ) {
      return;
    }
    try {
      await api.cpFitsDelete(entry.fitId);
      statusMsg = `Deleted exploratory ${CP_MODEL_LABELS[entry.model]} fit (${Math.round(entry.cp)} W).`;
      bumpData();
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const timelineWidth = 720;
  const bounds = $derived.by(() => {
    const dates: Date[] = [];
    for (const s of activeSchedule) {
      dates.push(parseDate(s.from), parseDate(s.to));
    }
    for (const e of entries) {
      dates.push(parseDate(e.dataFrom), parseDate(e.dataTo));
    }
    if (dates.length === 0) {
      const now = new Date();
      return [new Date(now.getFullYear(), 0, 1), now] as [Date, Date];
    }
    const [lo, hi] = d3.extent(dates) as [Date, Date];
    const spanMs = Math.max(86_400_000 * 30, hi.getTime() - lo.getTime());
    const padMs = spanMs * 0.04;
    return [new Date(lo.getTime() - padMs), new Date(hi.getTime() + padMs)] as [Date, Date];
  });

  const xScale = $derived(d3.scaleTime().domain(bounds).range([0, timelineWidth]));
  const ticks = $derived(xScale.ticks(8));
  const todayX = $derived(xScale(parseDate(today)));

  function barRect(from: string, to: string): { x: number; w: number } {
    const x0 = xScale(parseDate(from));
    const x1 = xScale(parseDate(to));
    return { x: x0, w: Math.max(6, x1 - x0) };
  }

  function formatTick(d: Date): string {
    if (d.getMonth() === 0 && d.getDate() === 1) {
      return String(d.getFullYear());
    }
    return d.toLocaleDateString(undefined, { month: "short", year: "numeric" });
  }
</script>

<div class="modal-backdrop">
  <div class="modal gantt-modal">
    <div class="row header">
      <div class="grow">
        <h3>Active CP timeline &amp; fit schedule</h3>
        <p class="muted">
          Active CP sets the CP &amp; W′ used for training load (TSS/PMC), power zones, and Mean-Max from each start date until superseded.
          Suggested model order: <b>eCP &gt; 3P Morton &gt; 2P &gt; Manual</b>.
        </p>
      </div>
      <select
        value={sport}
        onchange={(e) => (selectedSport = (e.target as HTMLSelectElement).value as Sport)}
        aria-label="Sport"
      >
        <option value="bike">Bike</option>
        <option value="run">Run</option>
        <option value="ski">Ski</option>
        <option value="row">Row</option>
      </select>
      <button onclick={onclose}>Close</button>
    </div>

    <div class="legend row">
      {#each (["extended", "three_param", "two_param", "manual"] as const) as m (m)}
        <span class="legend-item">
          <span class="swatch" style:background={CP_MODEL_COLOURS[m]}></span>
          {CP_MODEL_LABELS[m]}
        </span>
      {/each}
      <span class="muted">· Solid bar = active for load/zones · Translucent bar = fit data range</span>
    </div>

    {#if error}<p class="error">{error}</p>{/if}
    {#if statusMsg}<p class="muted">{statusMsg}</p>{/if}

    {#if entries.length === 0}
      <p class="muted empty">No saved CP fits or manual CP thresholds for {sport} yet.</p>
    {:else}
      <div class="gantt-scroll">
        <div class="gantt-grid">
          <div class="col-label head-cell">CP fits &amp; manual thresholds</div>
          <div class="col-timeline head-cell">
            <svg width={timelineWidth} height="28" class="axis-svg">
              {#each ticks as t (t.getTime())}
                {@const tx = xScale(t)}
                <line x1={tx} x2={tx} y1="18" y2="28" stroke="var(--border)" />
                <text x={tx + 3} y="14" font-size="11" fill="var(--muted)">{formatTick(t)}</text>
              {/each}
            </svg>
          </div>

          <!-- Top summary row: Active CP schedule actually used for load & zones -->
          <div class="col-label row-cell active-lane">
            <strong>Active CP schedule</strong>
            <span class="muted">({activeSchedule.length} span{activeSchedule.length === 1 ? "" : "s"})</span>
          </div>
          <div class="col-timeline row-cell active-lane">
            <svg width={timelineWidth} height="34" class="bar-svg">
              {#each ticks as t (t.getTime())}
                {@const tx = xScale(t)}
                <line x1={tx} x2={tx} y1="0" y2="34" stroke="var(--grid, rgba(128,128,128,0.18))" />
              {/each}
              {#if todayX >= 0 && todayX <= timelineWidth}
                <line x1={todayX} x2={todayX} y1="0" y2="34" stroke="var(--accent)" stroke-dasharray="3 2" />
              {/if}
              {#each activeSchedule as seg (seg.from + (seg.thresholdId ?? 0))}
                {@const r = barRect(seg.from, seg.to)}
                <g>
                  <rect
                    x={r.x}
                    y="5"
                    width={r.w}
                    height="24"
                    rx="4"
                    fill={CP_MODEL_COLOURS[seg.model]}
                    fill-opacity="0.88"
                    stroke="var(--bg)"
                    stroke-width="1"
                  />
                  {#if r.w >= 54}
                    <text x={r.x + 6} y="21" font-size="11" font-weight="600" fill="#fff">
                      {Math.round(seg.cp)} W ({CP_MODEL_LABELS[seg.model]})
                    </text>
                  {/if}
                  <title>
                    Active {CP_MODEL_LABELS[seg.model]}: CP {Math.round(seg.cp)} W{seg.wPrime ? ` · W′ ${(seg.wPrime / 1000).toFixed(1)} kJ` : ""} ({seg.from} – {seg.isCurrent ? "present" : seg.to})
                  </title>
                </g>
              {/each}
            </svg>
          </div>

          <!-- Individual fits & manual CP thresholds -->
          {#each entries as entry (entry.key)}
            {@const dataRect = barRect(entry.dataFrom, entry.dataTo)}
            {@const activeRect = entry.activeFrom && entry.activeTo ? barRect(entry.activeFrom, entry.activeTo) : null}
            <div class="col-label row-cell entry-cell">
              <div class="entry-top row">
                <span class="swatch" style:background={CP_MODEL_COLOURS[entry.model]}></span>
                <b>{Math.round(entry.cp)} W</b>
                {#if entry.wPrime}
                  <span class="muted">· {(entry.wPrime / 1000).toFixed(1)} kJ</span>
                {/if}
                <span class="pill" style:border-color={CP_MODEL_COLOURS[entry.model]}>
                  {CP_MODEL_LABELS[entry.model]}
                </span>
                {#if entry.activeFrom}
                  <span class="active-badge">Active</span>
                {:else}
                  <span class="muted">Exploratory</span>
                {/if}
              </div>
              <div class="entry-controls row">
                <input
                  type="date"
                  value={dateFor(entry)}
                  onchange={(e) => setDateFor(entry.key, (e.target as HTMLInputElement).value)}
                  title="Date from which this CP becomes active (for TSS/PMC, zones, and Mean-Max)"
                />
                {#if !entry.activeFrom}
                  <button
                    class="mini primary"
                    onclick={() => activateEntry(entry)}
                    title="Set this CP & W′ as your active threshold for TSS/PMC load, zones, and Mean-Max from this date"
                  >
                    Set active
                  </button>
                {:else if dateFor(entry) !== entry.activeFrom}
                  <button
                    class="mini primary"
                    onclick={() => activateEntry(entry)}
                    title="Move this active CP's effective start date to the selected date"
                  >
                    Update start
                  </button>
                {:else if entry.fitId !== null && entry.activeFrom !== entry.dataFrom}
                  <button
                    class="mini"
                    onclick={() => activateEntry(entry, entry.dataFrom)}
                    title={`Snap active start from ${entry.activeFrom} to the fit's data start (${entry.dataFrom})`}
                  >
                    Align to {entry.dataFrom}
                  </button>
                {/if}
                {#if entry.activeFrom}
                  <button class="mini danger" onclick={() => deactivateEntry(entry)}>
                    {entry.fitId !== null ? "Deactivate" : "Delete"}
                  </button>
                {:else if entry.fitId !== null}
                  <button
                    class="mini danger"
                    onclick={() => deleteExploratoryFit(entry)}
                    title="Permanently delete this exploratory fit"
                  >
                    Delete
                  </button>
                {/if}
                {#if entry.fitId !== null && onopenfit}
                  <button
                    class="mini"
                    onclick={() => {
                      const found = fits.find((f) => f.id === entry.fitId);
                      if (found) {
                        onopenfit(found);
                        onclose();
                      }
                    }}
                  >
                    Open
                  </button>
                {/if}
              </div>
            </div>

            <div class="col-timeline row-cell">
              <svg width={timelineWidth} height="48" class="bar-svg">
                {#each ticks as t (t.getTime())}
                  {@const tx = xScale(t)}
                  <line x1={tx} x2={tx} y1="0" y2="48" stroke="var(--grid, rgba(128,128,128,0.18))" />
                {/each}
                {#if todayX >= 0 && todayX <= timelineWidth}
                  <line x1={todayX} x2={todayX} y1="0" y2="48" stroke="var(--accent)" stroke-dasharray="3 2" />
                {/if}

                <!-- Data span (translucent) -->
                <rect
                  x={dataRect.x}
                  y="14"
                  width={dataRect.w}
                  height="20"
                  rx="4"
                  fill={CP_MODEL_COLOURS[entry.model]}
                  fill-opacity="0.22"
                  stroke={CP_MODEL_COLOURS[entry.model]}
                  stroke-dasharray={entry.activeFrom ? null : "4 2"}
                >
                  <title>Data range: {entry.dataFrom} – {entry.dataTo}</title>
                </rect>

                <!-- Active span (solid) -->
                {#if activeRect}
                  <rect
                    x={activeRect.x}
                    y="10"
                    width={activeRect.w}
                    height="28"
                    rx="4"
                    fill={CP_MODEL_COLOURS[entry.model]}
                    fill-opacity="0.82"
                  >
                    <title>Active for load/zones: {entry.activeFrom} – {entry.activeTo}</title>
                  </rect>
                  {#if activeRect.w >= 48}
                    <text x={activeRect.x + 6} y="28" font-size="11" font-weight="600" fill="#fff">
                      {Math.round(entry.cp)} W
                    </text>
                  {/if}
                {/if}
              </svg>
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .gantt-modal {
    width: min(1160px, 95vw);
    max-width: 95vw;
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .header {
    gap: 8px;
    align-items: flex-start;
  }
  .header h3 {
    margin: 0 0 2px;
  }
  .header p {
    margin: 0;
    font-size: 12px;
  }
  .legend {
    gap: 12px;
    flex-wrap: wrap;
    font-size: 12px;
  }
  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .swatch {
    width: 10px;
    height: 10px;
    border-radius: 2px;
    display: inline-block;
    flex: none;
  }
  .empty {
    padding: 16px 0;
  }
  .gantt-scroll {
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .gantt-grid {
    display: grid;
    grid-template-columns: minmax(340px, 380px) 720px;
    align-items: stretch;
  }
  .head-cell {
    font-weight: 600;
    font-size: 12px;
    border-bottom: 1px solid var(--border);
    padding: 6px 8px;
    background: var(--bg);
    position: sticky;
    top: 0;
    z-index: 2;
  }
  .row-cell {
    border-bottom: 1px solid var(--border);
    padding: 4px 8px;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .active-lane {
    background: var(--selection);
  }
  .col-label {
    border-right: 1px solid var(--border);
  }
  .col-timeline {
    padding: 0;
    overflow: hidden;
  }
  .entry-cell {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    padding: 6px 8px;
  }
  .entry-top {
    gap: 6px;
    flex-wrap: wrap;
    font-size: 12px;
  }
  .entry-controls {
    gap: 5px;
    flex-wrap: wrap;
  }
  .entry-controls input[type="date"] {
    font-size: 11px;
    padding: 1px 4px;
  }
  .pill {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .active-badge {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(89, 161, 79, 0.2);
    color: #59a14f;
    font-weight: 600;
  }
  .mini {
    padding: 1px 6px;
    font-size: 11px;
  }
  .axis-svg,
  .bar-svg {
    display: block;
  }
</style>
