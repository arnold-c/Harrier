<script lang="ts">
  // Which planners the Plan tab offers and which it opens on, and whether
  // a banner under the tab bar shows the next workout on the calendar
  // (off by default).
  import { PLAN_PAGES, type PlanPage } from "../../lib/plan-calendar";
  import { nextWorkoutBanner, plannerPrefs, saveNextWorkoutBanner, savePlannerPrefs } from "../../state/planner";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
</script>

<h3>Plan tab</h3>
<p class="muted">
  The adaptive planner suggests sessions from your fitness, readiness and availability; the manual planner lays out plans
  from templates. Turning the adaptive planner off hides it everywhere; its settings, each athlete's under Planner, are kept for when it is back on.
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label title="Show the adaptive plan on the Plan tab">
    <input
      type="checkbox"
      checked={$plannerPrefs.adaptive}
      onchange={(e) => feedback.run(() => savePlannerPrefs({ ...$plannerPrefs, adaptive: (e.target as HTMLInputElement).checked }), "Saved.")}
    />
    Use the adaptive planner
  </label>
  <label
    >Plan tab opens on
    <select
      value={$plannerPrefs.adaptive ? $plannerPrefs.defaultPage : "manual"}
      disabled={!$plannerPrefs.adaptive}
      onchange={(e) => feedback.run(() => savePlannerPrefs({ ...$plannerPrefs, defaultPage: (e.target as HTMLSelectElement).value as PlanPage }), "Saved.")}
    >
      {#each PLAN_PAGES as p (p.page)}<option value={p.page}>{p.label}</option>{/each}
    </select>
  </label>
  <label title="Today's workouts on the calendar still to do, or tomorrow's when today has none left. The adaptive planner's suggestions don't count until they are on the calendar.">
    <input
      type="checkbox"
      checked={$nextWorkoutBanner}
      onchange={(e) => feedback.run(() => saveNextWorkoutBanner((e.target as HTMLInputElement).checked), "Saved.")}
    />
    Show the next planned workout on the Activities, Overview, Calendar and Plan tabs
  </label>
</div>
