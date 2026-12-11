<script lang="ts">
  // Gantt timeline for choosing which CP fit or manual CP threshold is active
  // (used for training load & zones) across time. Groups overlapping fits into
  // non-bridging comparison groups with one-click active selection, split-apply
  // for wide fits spanning multiple groups, and exploratory fit deletion.
  import * as d3 from "d3";
  import { api, errorMessage } from "../../api/client";
  import type { SavedCpFit, Sport, Threshold } from "../../api/bindings";
  import { askConfirm } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import {
    CP_MODEL_COLOURS,
    CP_MODEL_LABELS,
    buildCpTimeline,
    clampBarRect,
    computeFullTimelineBounds,
    computeInitialTimelineBounds,
    cpGroupFoldKey,
    formatActiveSpansRange,
    visibleGroupNumbers,
    type CpModelKind,
    type CpOverlapGroup,
    type CpTimelineEntry,
    type SpannedGroupRef,
  } from "../../lib/cp-timeline";
  import { isoDate, parseDate } from "../../lib/format";
  import { bindings, shortcutHint } from "../../app/actions";
  import { bumpData, cpDefaultAnchor, dataVersion } from "../../state/context";
  import { backLabel, canGoBack, canGoForward, forwardLabel, goBack, goForward } from "../../state/history";

  let {
    initialSport = "bike",
    onclose,
    onopenfit,
    onsportchange,
  }: {
    initialSport?: Sport;
    onclose: () => void;
    onopenfit?: (fit: SavedCpFit) => void;
    onsportchange?: (sport: Sport) => void;
  } = $props();

  let selectedSport = $state<Sport | null>(null);
  const sport = $derived<Sport>(selectedSport ?? initialSport);
  let fits = $state<SavedCpFit[]>([]);
  let thresholds = $state<Threshold[]>([]);
  let error = $state<string | null>(null);
  let statusMsg = $state<string | null>(null);
  let activationDates = $state<Record<string, string>>({});
  let foldedGroups = $state<Record<string, boolean>>({});
  let zoomRange = $state<[Date, Date] | null>(null);
  let dragAnchorX = $state<number | null>(null);
  let dragCurrentX = $state<number | null>(null);
  let axisSvgEl = $state<SVGSVGElement | null>(null);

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
  const groups = $derived(timeline.groups);
  const groupNumbers = $derived(visibleGroupNumbers(groups));
  const multiGroups = $derived(groups.filter((g) => g.entries.length > 1));
  const allFolded = $derived(
    multiGroups.length > 0 && multiGroups.every((g) => Boolean(foldedGroups[cpGroupFoldKey(sport, g)])),
  );

  function isGroupFolded(group: CpOverlapGroup): boolean {
    return group.entries.length > 1 && Boolean(foldedGroups[cpGroupFoldKey(sport, group)]);
  }

  function toggleGroupFold(group: CpOverlapGroup) {
    if (group.entries.length <= 1) return;
    const key = cpGroupFoldKey(sport, group);
    foldedGroups = { ...foldedGroups, [key]: !foldedGroups[key] };
  }

  function setAllFolded(folded: boolean) {
    const next = { ...foldedGroups };
    for (const g of multiGroups) {
      next[cpGroupFoldKey(sport, g)] = folded;
    }
    foldedGroups = next;
  }

  function defaultDateFor(entry: CpTimelineEntry): string {
    return $cpDefaultAnchor === "end" ? entry.dataTo : entry.dataFrom;
  }

  function dateFor(entry: CpTimelineEntry): string {
    return activationDates[entry.key] ?? entry.activeFrom ?? defaultDateFor(entry);
  }

  function setDateFor(key: string, val: string) {
    activationDates = { ...activationDates, [key]: val };
  }

  async function saveThresholdFor(entry: CpTimelineEntry, validFrom: string) {
    if (entry.fitId !== null) {
      await api.cpSaveThresholds(entry.fitId, validFrom);
    } else {
      const source = entry.source || "manual";
      await api.thresholdsUpsert({
        id: null,
        sport,
        sub_sport: entry.subSport,
        kind: "cp",
        value: entry.cp,
        valid_from: validFrom,
        source,
      });
      if (entry.wPrime !== null && entry.wPrime > 0) {
        await api.thresholdsUpsert({
          id: null,
          sport,
          sub_sport: entry.subSport,
          kind: "w_prime",
          value: entry.wPrime,
          valid_from: validFrom,
          source,
        });
      }
    }
  }

  /**
   * Activates `entry` inside `group` (replacing any competing active CP threshold
   * belonging to other entries in the same group so only one option per group is active).
   */
  async function activateInGroup(group: CpOverlapGroup, entry: CpTimelineEntry, overrideDate?: string) {
    const validFrom = overrideDate ?? dateFor(entry);
    if (!validFrom) return;
    try {
      const toDelete = new Set<number>();

      // If moving this entry's own primary threshold, remove the old one first.
      if (entry.thresholdId !== null) toDelete.add(entry.thresholdId);
      if (entry.wPrimeThresholdId !== null) toDelete.add(entry.wPrimeThresholdId);

      // Deactivate competing fit-backed thresholds in the same overlap group.
      for (const peer of group.entries) {
        if (peer.key === entry.key || peer.fitId === null) continue;
        for (const sp of peer.activeSpans) {
          if (sp.from >= group.from && sp.from <= group.to) {
            if (sp.thresholdId !== null) toDelete.add(sp.thresholdId);
            if (sp.wPrimeThresholdId !== null) toDelete.add(sp.wPrimeThresholdId);
          }
        }
      }

      // Also clear any threshold on the exact same target valid_from date.
      for (const t of thresholds) {
        if (
          (t.kind === "cp" || t.kind === "w_prime") &&
          (t.sport === sport || t.sport === null) &&
          t.valid_from === validFrom &&
          t.id !== null
        ) {
          toDelete.add(t.id);
        }
      }

      for (const id of toDelete) {
        await api.thresholdsDelete(id);
      }

      await saveThresholdFor(entry, validFrom);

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

  /**
   * Applies a long spanning fit starting from a later overlap group's start date
   * (splitting its application cleanly onto that later contiguous group without
   * altering earlier groups).
   */
  async function splitApplyToGroup(entry: CpTimelineEntry, targetRef: SpannedGroupRef) {
    const targetGroup = groups.find((g) => g.index === targetRef.groupIndex);
    const validFrom = targetRef.startDate;
    try {
      const toDelete = new Set<number>();
      if (targetGroup) {
        for (const peer of targetGroup.entries) {
          if (peer.fitId === null) continue;
          for (const sp of peer.activeSpans) {
            if (sp.from >= targetGroup.from && sp.from <= targetGroup.to) {
              if (sp.thresholdId !== null) toDelete.add(sp.thresholdId);
              if (sp.wPrimeThresholdId !== null) toDelete.add(sp.wPrimeThresholdId);
            }
          }
        }
      }
      for (const t of thresholds) {
        if (
          (t.kind === "cp" || t.kind === "w_prime") &&
          (t.sport === sport || t.sport === null) &&
          t.valid_from === validFrom &&
          t.id !== null
        ) {
          toDelete.add(t.id);
        }
      }
      for (const id of toDelete) {
        await api.thresholdsDelete(id);
      }
      await saveThresholdFor(entry, validFrom);
      const targetNum = groupNumbers.get(targetRef.groupIndex);
      statusMsg = targetNum
        ? `Applied ${CP_MODEL_LABELS[entry.model]} CP ${Math.round(entry.cp)} W to Group ${targetNum} starting ${validFrom}.`
        : `Applied ${CP_MODEL_LABELS[entry.model]} CP ${Math.round(entry.cp)} W starting ${validFrom}.`;
      bumpData();
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function deactivateEntry(entry: CpTimelineEntry) {
    const idsToDelete = entry.activeSpans
      .flatMap((s) => [s.thresholdId, s.wPrimeThresholdId])
      .filter((id): id is number => id !== null);
    if (idsToDelete.length === 0) return;
    if (
      !(await askConfirm(
        entry.fitId !== null
          ? `Stop using ${CP_MODEL_LABELS[entry.model]} CP ${Math.round(entry.cp)} W for load & zone calculations? The saved fit itself is kept.`
          : `Delete ${entry.model === "gc" ? "GC" : "manual"} CP threshold ${Math.round(entry.cp)} W from ${entry.activeFrom}?`,
        { action: entry.fitId !== null ? "Deactivate" : "Delete", danger: true },
      ))
    ) {
      return;
    }
    try {
      for (const id of idsToDelete) {
        await api.thresholdsDelete(id);
      }
      statusMsg = `Removed active CP threshold for ${Math.round(entry.cp)} W.`;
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
  const fullBounds = $derived(computeFullTimelineBounds(activeSchedule, entries));
  const initialBounds = $derived(computeInitialTimelineBounds(activeSchedule, entries));
  const bounds = $derived<[Date, Date]>(zoomRange ?? initialBounds);
  const hasWiderFullRange = $derived(
    fullBounds[0].getTime() < initialBounds[0].getTime() - 86_400_000 ||
      fullBounds[1].getTime() > initialBounds[1].getTime() + 86_400_000,
  );
  const isFullRangeActive = $derived(
    zoomRange !== null &&
      zoomRange[0].getTime() === fullBounds[0].getTime() &&
      zoomRange[1].getTime() === fullBounds[1].getTime(),
  );
  const hasFitEntries = $derived(entries.some((e) => e.fitId !== null));

  const xScale = $derived(d3.scaleTime().domain(bounds).range([0, timelineWidth]));
  const ticks = $derived(xScale.ticks(8));
  const todayX = $derived(xScale(parseDate(today)));

  const dragSelection = $derived.by(() => {
    if (dragAnchorX === null || dragCurrentX === null) return null;
    const x0 = Math.min(dragAnchorX, dragCurrentX);
    const x1 = Math.max(dragAnchorX, dragCurrentX);
    if (x1 - x0 < 3) return null;
    return {
      x: x0,
      w: x1 - x0,
      from: isoDate(xScale.invert(x0)),
      to: isoDate(xScale.invert(x1)),
    };
  });

  function localAxisX(e: PointerEvent): number {
    if (!axisSvgEl) return 0;
    const rect = axisSvgEl.getBoundingClientRect();
    if (rect.width <= 0) return 0;
    const x = ((e.clientX - rect.left) / rect.width) * timelineWidth;
    return Math.max(0, Math.min(timelineWidth, x));
  }

  function onAxisPointerDown(e: PointerEvent) {
    if (e.button !== 0 || !axisSvgEl) return;
    axisSvgEl.setPointerCapture(e.pointerId);
    const x = localAxisX(e);
    dragAnchorX = x;
    dragCurrentX = x;
  }

  function onAxisPointerMove(e: PointerEvent) {
    if (dragAnchorX === null) return;
    dragCurrentX = localAxisX(e);
  }

  function finishAxisDrag(e: PointerEvent, commit: boolean) {
    if (dragAnchorX === null) return;
    if (axisSvgEl?.hasPointerCapture(e.pointerId)) {
      axisSvgEl.releasePointerCapture(e.pointerId);
    }
    const x0 = Math.min(dragAnchorX, dragCurrentX ?? dragAnchorX);
    const x1 = Math.max(dragAnchorX, dragCurrentX ?? dragAnchorX);
    dragAnchorX = null;
    dragCurrentX = null;
    if (!commit || x1 - x0 < 8) return;
    const d0 = xScale.invert(x0);
    const d1 = xScale.invert(x1);
    if (d1.getTime() - d0.getTime() < 86_400_000) return;
    zoomRange = [d0, d1];
  }

  function resetZoom() {
    zoomRange = null;
  }

  function showFullRange() {
    zoomRange = [new Date(fullBounds[0].getTime()), new Date(fullBounds[1].getTime())];
  }

  function barRect(from: string, to: string): { x: number; w: number; visible: boolean } {
    const x0 = xScale(parseDate(from));
    const x1 = xScale(parseDate(to));
    return clampBarRect(x0, x1, timelineWidth, 6);
  }

  function staticFill(model: CpModelKind, suffix: string): string {
    if (model === "manual") return `url(#cp-manual-hatch-${suffix})`;
    if (model === "gc") return `url(#cp-gc-hatch-${suffix})`;
    return CP_MODEL_COLOURS[model];
  }

  function isStaticModel(model: CpModelKind): boolean {
    return model === "manual" || model === "gc";
  }

  function staticTooltipSuffix(model: CpModelKind): string {
    return model === "gc" ? " (GC import)" : " (manual static value)";
  }

  function formatTick(d: Date): string {
    const spanDays = (bounds[1].getTime() - bounds[0].getTime()) / 86_400_000;
    if (spanDays <= 120) {
      return d.toLocaleDateString(undefined, { day: "numeric", month: "short" });
    }
    if (d.getMonth() === 0 && d.getDate() === 1) {
      return String(d.getFullYear());
    }
    return d.toLocaleDateString(undefined, { month: "short", year: "numeric" });
  }

  function inspectFitById(fitId: number | null) {
    if (fitId === null || !onopenfit) return;
    const found = fits.find((f) => f.id === fitId);
    if (found) {
      onopenfit(found);
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal gantt-modal">
    <div class="row header">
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
      <div class="grow">
        <h3>Active CP timeline &amp; fit schedule</h3>
        <p class="muted">
          Active CP sets the CP &amp; W′ used for training load (TSS/PMC), power zones, and Mean-Max from each start date until superseded.
          Overlapping fits are grouped so you can pick the active option; suggested model order: <b>eCP &gt; 3P Morton &gt; 2P &gt; GC &gt; Manual</b>.
        </p>
      </div>
      <select
        value={sport}
        onchange={(e) => {
          const next = (e.target as HTMLSelectElement).value as Sport;
          selectedSport = next;
          zoomRange = null;
          onsportchange?.(next);
        }}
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
      {#each (["extended", "three_param", "two_param", "gc", "manual"] as const) as m (m)}
        <span class="legend-item">
          <span class="swatch" style:background={CP_MODEL_COLOURS[m]}></span>
          {CP_MODEL_LABELS[m]}
        </span>
      {/each}
      <span class="muted">· Drag across top date axis to zoom · Double-click axis to reset</span>
      <span class="grow"></span>
      {#if dragSelection}
        <span class="zoom-readout">{dragSelection.from} – {dragSelection.to}</span>
      {:else if zoomRange}
        <span class="zoom-readout">{isoDate(zoomRange[0])} – {isoDate(zoomRange[1])}</span>
      {/if}
      {#if zoomRange !== null}
        <button type="button" class="mini" onclick={resetZoom} title="Reset timeline zoom to default range">
          {hasFitEntries ? "Fit range" : "Reset zoom"}
        </button>
      {/if}
      {#if hasWiderFullRange && !isFullRangeActive}
        <button type="button" class="mini" onclick={showFullRange} title="Zoom out to include all entries (including older GC / manual thresholds)">
          Full range
        </button>
      {/if}
    </div>

    {#if error}<p class="error">{error}</p>{/if}
    {#if statusMsg}<p class="muted">{statusMsg}</p>{/if}

    {#if entries.length === 0}
      <p class="muted empty">No saved CP fits, GC imports, or manual CP thresholds for {sport} yet.</p>
    {:else}
      <div class="gantt-scroll">
        <div class="gantt-grid">
          <div class="col-label head-cell head-label">
            <span>CP fits, GC &amp; manual thresholds</span>
            {#if multiGroups.length > 0}
              <button
                type="button"
                class="mini"
                onclick={() => setAllFolded(!allFolded)}
                title={allFolded ? "Expand all overlap groups" : "Fold all overlap groups"}
              >
                {allFolded ? "Expand all" : "Fold all"}
              </button>
            {/if}
          </div>
          <div class="col-timeline head-cell">
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <svg
              bind:this={axisSvgEl}
              width={timelineWidth}
              height="28"
              class="axis-svg axis-zoomable"
              onpointerdown={onAxisPointerDown}
              onpointermove={onAxisPointerMove}
              onpointerup={(e) => finishAxisDrag(e, true)}
              onpointercancel={(e) => finishAxisDrag(e, false)}
              ondblclick={resetZoom}
            >
              <title>Drag across timeline axis to zoom · Double-click to reset</title>
              <rect x="0" y="0" width={timelineWidth} height="28" fill="transparent" />
              {#if dragSelection}
                <rect
                  x={dragSelection.x}
                  y="0"
                  width={dragSelection.w}
                  height="28"
                  fill="var(--accent)"
                  fill-opacity="0.24"
                  stroke="var(--accent)"
                  stroke-width="1"
                />
              {/if}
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
              <defs>
                <pattern id="cp-manual-hatch-top" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <rect width="6" height="6" fill={CP_MODEL_COLOURS.manual} fill-opacity="0.72" />
                  <line x1="0" y1="0" x2="0" y2="6" stroke="#fff" stroke-width="1.5" stroke-opacity="0.45" />
                </pattern>
                <pattern id="cp-gc-hatch-top" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                  <rect width="6" height="6" fill={CP_MODEL_COLOURS.gc} fill-opacity="0.78" />
                  <line x1="0" y1="0" x2="0" y2="6" stroke="#fff" stroke-width="1.5" stroke-opacity="0.4" />
                </pattern>
              </defs>
              {#each ticks as t (t.getTime())}
                {@const tx = xScale(t)}
                <line x1={tx} x2={tx} y1="0" y2="34" stroke="var(--grid, rgba(128,128,128,0.18))" />
              {/each}
              {#if todayX >= 0 && todayX <= timelineWidth}
                <line x1={todayX} x2={todayX} y1="0" y2="34" stroke="var(--accent)" stroke-dasharray="3 2" />
              {/if}
              {#each activeSchedule as seg (seg.from + (seg.thresholdId ?? 0))}
                {@const r = barRect(seg.from, seg.to)}
                {#if r.visible}
                  {@const clickable = seg.fitId !== null && !!onopenfit}
                  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                  <g class:bar-clickable={clickable} onclick={() => inspectFitById(seg.fitId)}>
                    <rect
                      x={r.x}
                      y="5"
                      width={r.w}
                      height="24"
                      rx="4"
                      fill={staticFill(seg.model, "top")}
                      fill-opacity={isStaticModel(seg.model) ? 1 : 0.88}
                      stroke="var(--bg)"
                      stroke-width="1"
                    />
                    {#if r.w >= 54}
                      <text x={r.x + 6} y="21" font-size="11" font-weight="600" fill="#fff">
                        {Math.round(seg.cp)} W ({CP_MODEL_LABELS[seg.model]})
                      </text>
                    {/if}
                    <title>
                      Active {CP_MODEL_LABELS[seg.model]}: CP {Math.round(seg.cp)} W{seg.wPrime ? ` · W′ ${(seg.wPrime / 1000).toFixed(1)} kJ` : ""} ({seg.from} – {seg.isCurrent ? "present" : seg.to}){clickable ? " — click to inspect fit" : staticTooltipSuffix(seg.model)}
                    </title>
                  </g>
                {/if}
              {/each}
            </svg>
          </div>

          <!-- Overlap groups (singletons render standalone without a group header or radio) -->
          {#each groups as group (group.index)}
            {@const isMultiGroup = group.entries.length > 1}
            {@const groupNum = groupNumbers.get(group.index) ?? group.index}
            {@const folded = isGroupFolded(group)}
            {@const activeEntry = group.activeEntryKey ? group.entries.find((e) => e.key === group.activeEntryKey) ?? null : null}
            {#if isMultiGroup}
              {@const groupRect = barRect(group.from, group.to)}
              <div class="col-label group-header">
                <button
                  type="button"
                  class="group-toggle"
                  aria-expanded={!folded}
                  onclick={() => toggleGroupFold(group)}
                  title={folded ? `Expand Group ${groupNum}` : `Fold Group ${groupNum}`}
                >
                  <span class="chevron" aria-hidden="true">{folded ? "▸" : "▾"}</span>
                  <strong>Group {groupNum}: {group.from} – {group.to}</strong>
                  <span class="muted">({group.entries.length} options)</span>
                  {#if folded && activeEntry}
                    <span class="folded-summary">
                      <span class="swatch" style:background={CP_MODEL_COLOURS[activeEntry.model]}></span>
                      <span>{Math.round(activeEntry.cp)} W</span>
                    </span>
                  {/if}
                </button>
              </div>
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
              <div
                class="col-timeline group-header group-header-timeline"
                onclick={() => toggleGroupFold(group)}
                title={folded ? `Click to expand Group ${groupNum}` : `Click to fold Group ${groupNum}`}
              >
                <svg width={timelineWidth} height="24" class="bar-svg">
                  {#each ticks as t (t.getTime())}
                    {@const tx = xScale(t)}
                    <line x1={tx} x2={tx} y1="0" y2="24" stroke="var(--grid, rgba(128,128,128,0.18))" />
                  {/each}
                  {#if todayX >= 0 && todayX <= timelineWidth}
                    <line x1={todayX} x2={todayX} y1="0" y2="24" stroke="var(--accent)" stroke-dasharray="3 2" />
                  {/if}
                  {#if groupRect.visible}
                    <rect
                      x={groupRect.x}
                      y="8"
                      width={groupRect.w}
                      height="8"
                      rx="3"
                      fill="var(--border)"
                      fill-opacity="0.55"
                    />
                  {/if}
                  {#if folded && activeEntry}
                    {#each activeEntry.activeSpans as sp (sp.from + (sp.thresholdId ?? 0))}
                      {@const activeRect = barRect(sp.from, sp.to)}
                      {#if activeRect.visible}
                        <rect
                          x={activeRect.x}
                          y="6"
                          width={activeRect.w}
                          height="12"
                          rx="3"
                          fill={CP_MODEL_COLOURS[activeEntry.model]}
                          fill-opacity="0.82"
                        >
                          <title>
                            Active {CP_MODEL_LABELS[activeEntry.model]}: {Math.round(activeEntry.cp)} W ({sp.from} – {sp.isCurrent ? "present" : sp.to})
                          </title>
                        </rect>
                      {/if}
                    {/each}
                  {/if}
                </svg>
              </div>
            {/if}

            {#if !folded}
              {#each group.entries as entry (entry.key)}
                {@const dataRect = barRect(entry.dataFrom, entry.dataTo)}
                {@const isGroupActive = group.activeEntryKey === entry.key}
                {@const isRecommended = isMultiGroup && group.recommendedKey === entry.key}
                <div class="col-label row-cell entry-cell" class:selected-entry={isGroupActive}>
                  <div class="entry-top row">
                    {#if isMultiGroup}
                      <input
                        type="radio"
                        name={`cp-group-${group.index}`}
                        checked={isGroupActive}
                        onchange={() => void activateInGroup(group, entry)}
                        title={`Select ${CP_MODEL_LABELS[entry.model]} (${Math.round(entry.cp)} W) as active for Group ${groupNum}`}
                      />
                    {/if}
                    <span class="swatch" style:background={CP_MODEL_COLOURS[entry.model]}></span>
                    <b>{Math.round(entry.cp)} W</b>
                    {#if entry.wPrime}
                      <span class="muted">· {(entry.wPrime / 1000).toFixed(1)} kJ</span>
                    {/if}
                    {#if entry.fitId !== null && onopenfit}
                      <button
                        type="button"
                        class="pill pill-btn"
                        style:border-color={CP_MODEL_COLOURS[entry.model]}
                        style:color={CP_MODEL_COLOURS[entry.model]}
                        onclick={() => inspectFitById(entry.fitId)}
                        title="Click to open this CP fit's curve and effort data"
                      >
                        {CP_MODEL_LABELS[entry.model]} ↗
                      </button>
                    {:else}
                      <span
                        class="pill"
                        class:pill-gc={entry.model === "gc"}
                        class:pill-manual={entry.model !== "gc"}
                        style:border-color={CP_MODEL_COLOURS[entry.model]}
                        title={entry.model === "gc"
                          ? `Imported from GoldenCheetah (${entry.source})`
                          : "Manually entered static CP threshold (no fitted curve)"}
                      >
                        {entry.model === "gc" ? CP_MODEL_LABELS.gc : `${CP_MODEL_LABELS[entry.model]} (static)`}
                      </span>
                    {/if}
                    {#if entry.activeSpans.length > 0}
                      <span class="active-badge">
                        Active{entry.activeSpans.length > 1 ? ` ×${entry.activeSpans.length}` : ""}
                      </span>
                      {#if !isMultiGroup}
                        <span class="muted active-range">{formatActiveSpansRange(entry)}</span>
                      {/if}
                    {:else}
                      <span class="muted">Exploratory</span>
                      {#if !isMultiGroup}
                        <span class="muted active-range">{entry.dataFrom} – {entry.dataTo}</span>
                      {/if}
                    {/if}
                    {#if isRecommended && !isGroupActive}
                      <span class="rec-badge" title="Preferred model order: eCP > 3P > 2P > GC > Manual">Suggested</span>
                    {/if}
                  </div>
                  <div class="entry-controls row">
                    <input
                      type="date"
                      value={dateFor(entry)}
                      onchange={(e) => setDateFor(entry.key, (e.target as HTMLInputElement).value)}
                      title="Date from which this CP becomes active (for TSS/PMC, zones, and Mean-Max)"
                    />
                    {#if entry.fitId !== null}
                      <button
                        class="mini"
                        onclick={() =>
                          entry.activeFrom
                            ? void activateInGroup(group, entry, entry.dataFrom)
                            : setDateFor(entry.key, entry.dataFrom)}
                        title={`Anchor to fit start (${entry.dataFrom})`}
                      >
                        Start
                      </button>
                      <button
                        class="mini"
                        onclick={() =>
                          entry.activeFrom
                            ? void activateInGroup(group, entry, entry.dataTo)
                            : setDateFor(entry.key, entry.dataTo)}
                        title={`Anchor to fit end (${entry.dataTo})`}
                      >
                        End
                      </button>
                    {/if}
                    {#if !entry.activeFrom}
                      <button
                        class="mini primary"
                        onclick={() => void activateInGroup(group, entry)}
                        title={isMultiGroup
                          ? `Set this CP & W′ as active for Group ${groupNum} from this date`
                          : "Set this CP & W′ as active from this date"}
                      >
                        Set active
                      </button>
                    {:else if dateFor(entry) !== entry.activeFrom}
                      <button
                        class="mini primary"
                        onclick={() => void activateInGroup(group, entry)}
                        title="Move this active CP's effective start date to the selected date"
                      >
                        Update start
                      </button>
                    {/if}
                    {#if entry.activeSpans.length > 0}
                      <button class="mini danger" onclick={() => void deactivateEntry(entry)}>
                        {entry.fitId !== null ? "Deactivate" : "Delete"}
                      </button>
                    {:else if entry.fitId !== null}
                      <button
                        class="mini danger"
                        onclick={() => void deleteExploratoryFit(entry)}
                        title="Permanently delete this exploratory fit"
                      >
                        Delete
                      </button>
                    {/if}
                    {#if entry.fitId !== null && onopenfit}
                      <button class="mini" onclick={() => inspectFitById(entry.fitId)}>
                        Open
                      </button>
                    {/if}
                  </div>
                  {#if entry.spannedLaterGroups.length > 0}
                    <div class="split-row row">
                      <span class="muted">Spans later:</span>
                      {#each entry.spannedLaterGroups as ref (ref.groupIndex)}
                        {@const targetNum = groupNumbers.get(ref.groupIndex)}
                        <button
                          class="mini"
                          onclick={() => void splitApplyToGroup(entry, ref)}
                          title={targetNum
                            ? `Split and apply this fit starting at Group ${targetNum} (${ref.startDate}) without changing earlier groups`
                            : `Split and apply this fit starting at ${ref.startDate} without changing earlier entries`}
                        >
                          Apply from {ref.startDate}{targetNum ? ` (G${targetNum})` : ""}
                        </button>
                      {/each}
                    </div>
                  {/if}
                </div>

                <div class="col-timeline row-cell" class:selected-entry={isGroupActive}>
                  <svg width={timelineWidth} height={entry.spannedLaterGroups.length > 0 ? 58 : 48} class="bar-svg">
                    <defs>
                      <pattern id={`cp-manual-hatch-${entry.key}`} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                        <rect width="6" height="6" fill={CP_MODEL_COLOURS.manual} fill-opacity="0.72" />
                        <line x1="0" y1="0" x2="0" y2="6" stroke="#fff" stroke-width="1.5" stroke-opacity="0.45" />
                      </pattern>
                      <pattern id={`cp-gc-hatch-${entry.key}`} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
                        <rect width="6" height="6" fill={CP_MODEL_COLOURS.gc} fill-opacity="0.78" />
                        <line x1="0" y1="0" x2="0" y2="6" stroke="#fff" stroke-width="1.5" stroke-opacity="0.4" />
                      </pattern>
                    </defs>
                    {#each ticks as t (t.getTime())}
                      {@const tx = xScale(t)}
                      <line x1={tx} x2={tx} y1="0" y2="58" stroke="var(--grid, rgba(128,128,128,0.18))" />
                    {/each}
                    {#if todayX >= 0 && todayX <= timelineWidth}
                      <line x1={todayX} x2={todayX} y1="0" y2="58" stroke="var(--accent)" stroke-dasharray="3 2" />
                    {/if}

                    <!-- Data span (translucent; clickable when backed by a CP fit) -->
                    {#if dataRect.visible}
                      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                      <g
                        class:bar-clickable={entry.fitId !== null && !!onopenfit}
                        onclick={() => inspectFitById(entry.fitId)}
                      >
                        <rect
                          x={dataRect.x}
                          y="14"
                          width={dataRect.w}
                          height="20"
                          rx="4"
                          fill={CP_MODEL_COLOURS[entry.model]}
                          fill-opacity="0.22"
                          stroke={CP_MODEL_COLOURS[entry.model]}
                          stroke-dasharray={entry.activeSpans.length > 0 ? null : "4 2"}
                        >
                          <title>
                            Data range: {entry.dataFrom} – {entry.dataTo}{entry.fitId !== null ? " — click to inspect CP fit" : staticTooltipSuffix(entry.model)}
                          </title>
                        </rect>
                      </g>
                    {/if}

                    <!-- Active spans (solid; supports multiple spans when split across groups) -->
                    {#each entry.activeSpans as sp (sp.from + (sp.thresholdId ?? 0))}
                      {@const activeRect = barRect(sp.from, sp.to)}
                      {#if activeRect.visible}
                        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                        <g
                          class:bar-clickable={entry.fitId !== null && !!onopenfit}
                          onclick={() => inspectFitById(entry.fitId)}
                        >
                          <rect
                            x={activeRect.x}
                            y="10"
                            width={activeRect.w}
                            height="28"
                            rx="4"
                            fill={staticFill(entry.model, entry.key)}
                            fill-opacity={isStaticModel(entry.model) ? 1 : 0.82}
                          >
                            <title>
                              Active for load/zones: {sp.from} – {sp.to}{entry.fitId !== null ? " — click to inspect CP fit" : staticTooltipSuffix(entry.model)}
                            </title>
                          </rect>
                          {#if activeRect.w >= 48}
                            <text x={activeRect.x + 6} y="28" font-size="11" font-weight="600" fill="#fff">
                              {Math.round(entry.cp)} W
                            </text>
                          {/if}
                        </g>
                      {/if}
                    {/each}
                  </svg>
                </div>
              {/each}
            {/if}
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .gantt-modal {
    width: min(1180px, 95vw);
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
  .modal-nav {
    display: flex;
    gap: 2px;
  }
  .modal-nav button {
    font-size: calc(15px * var(--font-scale, 1));
    line-height: 1;
    padding: 2px 7px;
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
    grid-template-columns: minmax(360px, 410px) 720px;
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
  .head-label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .group-header {
    background: rgba(128, 128, 128, 0.08);
    border-bottom: 1px solid var(--border);
    padding: 0;
    font-size: 12px;
    display: flex;
    align-items: stretch;
  }
  .group-toggle {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 4px 8px;
    background: transparent;
    border: none;
    border-radius: 0;
    text-align: left;
    font-size: inherit;
  }
  .group-toggle:hover {
    background: var(--selection);
    border-color: transparent;
  }
  .group-header-timeline {
    cursor: pointer;
  }
  .group-header-timeline:hover {
    background: var(--selection);
  }
  .chevron {
    display: inline-block;
    width: 10px;
    text-align: center;
    color: var(--muted);
    flex: none;
  }
  .folded-summary {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    font-weight: 600;
    white-space: nowrap;
  }
  .active-range {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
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
  .selected-entry {
    background: rgba(89, 161, 79, 0.06);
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
  .entry-controls,
  .split-row {
    gap: 5px;
    flex-wrap: wrap;
    font-size: 11px;
  }
  .entry-controls input[type="date"] {
    font-size: 11px;
    padding: 1px 4px;
  }
  .pill {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid var(--border);
  }
  .pill-btn {
    background: transparent;
    cursor: pointer;
    font-weight: 600;
  }
  .pill-btn:hover {
    background: var(--selection);
  }
  .pill-manual {
    background: rgba(225, 87, 89, 0.14);
    color: #e15759;
  }
  .pill-gc {
    background: rgba(78, 121, 167, 0.16);
    color: #4e79a7;
    font-weight: 600;
  }
  .zoom-readout {
    font-size: 11px;
    font-variant-numeric: tabular-nums;
    color: var(--accent);
    font-weight: 600;
  }
  .axis-zoomable {
    cursor: crosshair;
    user-select: none;
    touch-action: none;
  }
  .bar-clickable {
    cursor: pointer;
  }
  .bar-clickable:hover rect {
    filter: brightness(1.12);
    stroke: var(--fg);
    stroke-width: 1.5;
  }
  .active-badge {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(89, 161, 79, 0.2);
    color: #59a14f;
    font-weight: 600;
  }
  .rec-badge {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: 4px;
    background: rgba(78, 121, 167, 0.18);
    color: var(--accent);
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
