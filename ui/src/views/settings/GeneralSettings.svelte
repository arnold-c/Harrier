<script lang="ts">
  // General settings: units, zoom, text size, first day of the week, and defaults.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { Season, Value } from "../../api/client";
  import { FONT_STEPS, ZOOM_STEPS, fontScale, setFontScale, setUnits, setZoom, zoom } from "../../lib/display";
  import { flattenSeasonTree } from "../../lib/seasons";
  import {
    ROLLING,
    activityListLimit,
    cpDefaultAnchor,
    customRanges,
    defaultOverviewRange,
    defaultOverviewRangeKey,
    hasUserPickedRange,
    parseDefaultOverviewRange,
    parseDefaultOverviewRangeKey,
    resolveDefaultOverviewRange,
    seasonsReversed,
    units,
  } from "../../state/context";
  import type { CpAnchor } from "../../state/context";
  import { replaceRangeChoice } from "../../state/history";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let weekStart = $state("mon");
  let seasons = $state<Season[]>([]);
  let seasonsLoaded = $state(false);
  let overviewDefaultTouched = false;

  const seasonRows = $derived(flattenSeasonTree(seasons, { reverse: $seasonsReversed }));
  const selectedOverviewDefaultKey = $derived.by(() => {
    const def = $defaultOverviewRange;
    if (def.type === "rolling") return defaultOverviewRangeKey(def);
    if (def.type === "custom") {
      return $customRanges.some((c) => c.id === def.id) ? defaultOverviewRangeKey(def) : "rolling:6w";
    }
    if (!seasonsLoaded) return defaultOverviewRangeKey(def);
    return seasons.some((s) => s.id === def.id) ? defaultOverviewRangeKey(def) : "rolling:6w";
  });

  onMount(async () => {
    try {
      seasons = await api.seasonsList();
    } catch {
      seasons = [];
    } finally {
      seasonsLoaded = true;
    }
    if (!inTauri()) return;
    weekStart = ((await api.settingsGet("week_start")) as string) ?? "mon";
    const savedLimit = await api.settingsGet("activity_list_limit");
    if (savedLimit === "all") activityListLimit.set(null);
    else if (typeof savedLimit === "number" && savedLimit > 0) activityListLimit.set(Math.round(savedLimit));
    const savedAnchor = await api.settingsGet("cp_default_anchor");
    if (savedAnchor === "start" || savedAnchor === "end") cpDefaultAnchor.set(savedAnchor);
    const savedOverviewDefault = await api.settingsGet("overview_default_range");
    if (!overviewDefaultTouched && savedOverviewDefault !== null && savedOverviewDefault !== undefined) {
      defaultOverviewRange.set(parseDefaultOverviewRange(savedOverviewDefault));
    }
  });

  async function saveActivityLimit(raw: string) {
    const next = raw === "all" ? null : Math.max(10, Math.round(Number(raw) || 200));
    activityListLimit.set(next);
    if (inTauri()) {
      await feedback.run(() => api.settingsSet("activity_list_limit", next === null ? "all" : next), "Saved.");
    }
  }

  async function saveCpAnchor(next: CpAnchor) {
    cpDefaultAnchor.set(next);
    if (inTauri()) {
      await feedback.run(() => api.settingsSet("cp_default_anchor", next), "Saved.");
    }
  }

  async function saveOverviewDefault(rawKey: string) {
    overviewDefaultTouched = true;
    const next = parseDefaultOverviewRangeKey(rawKey);
    defaultOverviewRange.set(next);
    if (!hasUserPickedRange()) {
      replaceRangeChoice(resolveDefaultOverviewRange(next, seasons, $customRanges));
    }
    if (inTauri()) {
      await feedback.run(() => api.settingsSet("overview_default_range", next as unknown as Value), "Saved.");
    }
  }
</script>

<h3>General</h3>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Units
    <select value={$units} onchange={(e) => feedback.run(() => setUnits((e.target as HTMLSelectElement).value as "metric" | "imperial"))}>
      <option value="metric">Metric</option>
      <option value="imperial">Imperial</option>
    </select>
  </label>
  <label>Zoom
    <select value={$zoom} onchange={(e) => setZoom(Number((e.target as HTMLSelectElement).value))} title="Scales everything. Its keyboard shortcuts are under Shortcuts">
      {#each ZOOM_STEPS as z (z)}<option value={z}>{Math.round(z * 100)}%</option>{/each}
    </select>
  </label>
  <label>Text size
    <select value={$fontScale} onchange={(e) => setFontScale(Number((e.target as HTMLSelectElement).value))} title="Scales text only. Its keyboard shortcuts are under Shortcuts">
      {#each FONT_STEPS as f (f)}<option value={f}>{Math.round(f * 100)}%</option>{/each}
    </select>
  </label>
  <label>Weeks start on
    <select bind:value={weekStart} onchange={() => feedback.run(() => api.settingsSet("week_start", weekStart), "Saved.")}>
      <option value="mon">Monday</option>
      <option value="sun">Sunday</option>
      <option value="sat">Saturday</option>
    </select>
  </label>
  <label>Activities shown at a time
    <select
      value={$activityListLimit === null ? "all" : String($activityListLimit)}
      onchange={(e) => void saveActivityLimit((e.target as HTMLSelectElement).value)}
    >
      <option value="100">100</option>
      <option value="200">200</option>
      <option value="500">500</option>
      <option value="1000">1,000</option>
      <option value="all">All activities</option>
    </select>
  </label>
  <label>Default overview view
    <select
      aria-label="Default overview view"
      value={selectedOverviewDefaultKey}
      onchange={(e) => void saveOverviewDefault((e.target as HTMLSelectElement).value)}
      title="Range, season, block, or phase selected by default when opening Overview"
    >
      {#if !seasonsLoaded && $defaultOverviewRange.type === "season"}
        <option value={defaultOverviewRangeKey($defaultOverviewRange)}>Loading…</option>
      {/if}
      <optgroup label="Rolling ranges">
        {#each ROLLING as r (r.key)}
          <option value={`rolling:${r.key}`}>{r.name}</option>
        {/each}
      </optgroup>
      {#if $customRanges.length}
        <optgroup label="Custom ranges">
          {#each $customRanges as cr (cr.id)}
            <option value={`custom:${cr.id}`}>
              {cr.name} ({cr.kind === "rolling" ? `last ${cr.days}d` : `${cr.from} – ${cr.to}`})
            </option>
          {/each}
        </optgroup>
      {/if}
      {#if seasonRows.length}
        <optgroup label="Seasons, blocks &amp; phases">
          {#each seasonRows as row (row.season.id)}
            {#if row.season.id !== null}
              <option value={`season:${row.season.id}`}>
                {"\u00A0".repeat(row.depth * 3)}{row.depth > 0 ? "↳ " : ""}{row.season.name}{row.season.kind !== "season" ? ` (${row.season.kind})` : ""} · {row.season.start_date} – {row.season.end_date}
              </option>
            {/if}
          {/each}
        </optgroup>
      {/if}
    </select>
  </label>
  <label>Default CP active date
    <select
      value={$cpDefaultAnchor}
      onchange={(e) => void saveCpAnchor((e.target as HTMLSelectElement).value as CpAnchor)}
      title="Whether newly saved CP fits default to becoming active at the start or end of the fitted data range"
    >
      <option value="start">Start of fit range</option>
      <option value="end">End of fit range</option>
    </select>
  </label>
</div>
