<script lang="ts">
  // Plan tab: its pages, like the Overview and Activities tabs: the
  // adaptive plan and the manual planner (plans and templates), the one
  // chosen in Settings first. With the adaptive planner off, only the
  // manual planner. The page shown is kept with the other tabs' pages, so
  // back and forward follow it.
  import { planPage, planPages, type PlanPage } from "../../lib/plan-calendar";
  import { selectedPages } from "../../state/context";
  import { plannerPrefs } from "../../state/planner";
  import PlansPanel from "../plans/PlansPanel.svelte";
  import AdaptivePlanPage from "./AdaptivePlanPage.svelte";

  const pages = $derived(planPages($plannerPrefs));
  const page = $derived(planPage($selectedPages.plan, $plannerPrefs));

  function choose(p: PlanPage) {
    selectedPages.update((m) => ({ ...m, plan: p }));
  }
</script>

<div class="plan-page">
  {#if pages.length > 1}
    <div class="bar row">
      {#each pages as p (p.page)}
        <button class:active={p.page === page} onclick={() => choose(p.page)}>{p.label}</button>
      {/each}
    </div>
  {/if}
  <div class="body">
    {#if page === "adaptive"}
      <AdaptivePlanPage />
    {:else}
      <PlansPanel />
    {/if}
  </div>
</div>

<style>
  .plan-page {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .bar {
    padding: 6px 16px 0;
  }
  .bar button {
    border-color: transparent;
  }
  .bar button.active {
    border-color: var(--border);
    background: var(--panel);
    font-weight: 600;
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 16px 16px;
  }
</style>
