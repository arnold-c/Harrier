<script lang="ts">
  // General settings: units, zoom, text size and the first day of the week.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import { FONT_STEPS, ZOOM_STEPS, fontScale, setFontScale, setUnits, setZoom, zoom } from "../../lib/display";
  import { activityListLimit, cpDefaultAnchor, units } from "../../state/context";
  import type { CpAnchor } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let weekStart = $state("mon");

  onMount(async () => {
    if (!inTauri()) return;
    weekStart = ((await api.settingsGet("week_start")) as string) ?? "mon";
    const savedLimit = await api.settingsGet("activity_list_limit");
    if (savedLimit === "all") activityListLimit.set(null);
    else if (typeof savedLimit === "number" && savedLimit > 0) activityListLimit.set(Math.round(savedLimit));
    const savedAnchor = await api.settingsGet("cp_default_anchor");
    if (savedAnchor === "start" || savedAnchor === "end") cpDefaultAnchor.set(savedAnchor);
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
