<script lang="ts">
  // General settings: units, zoom, text size and the first day of the week.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import { FONT_STEPS, ZOOM_STEPS, fontScale, setFontScale, setUnits, setZoom, zoom } from "../../lib/display";
  import { units } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let weekStart = $state("mon");

  onMount(async () => {
    if (inTauri()) weekStart = ((await api.settingsGet("week_start")) as string) ?? "mon";
  });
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
</div>
