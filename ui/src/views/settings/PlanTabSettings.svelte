<script lang="ts">
  // Which planners the Plan tab offers and which it opens on. With the
  // adaptive planner off, the Plan tab is the manual planner alone and the
  // Calendar and Activities tabs leave out tomorrow's suggested session.
  import { PLAN_PAGES, type PlanPage } from "../../lib/plan-calendar";
  import { plannerPrefs, savePlannerPrefs } from "../../state/planner";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
</script>

<h3>Plan tab</h3>
<p class="muted">
  The adaptive planner suggests sessions from your fitness, readiness and availability; the manual planner lays out plans
  from templates. Turning the adaptive planner off hides it everywhere; its settings below are kept for when it is back on.
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label title="Show the adaptive plan on the Plan tab and tomorrow's suggested session on the Calendar and Activities tabs">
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
</div>
