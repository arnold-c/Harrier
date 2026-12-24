<script lang="ts">
  // How many activities' metrics are out of date, and buttons to compute
  // them again: those out of date (a change of the processing rules
  // included), or every activity. The counts follow finished jobs, and
  // `version`, which a section bumps after a change that may outdate
  // metrics.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { MetricsStatus, RecomputeScope } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { dataVersion } from "../../state/context";
  import { Feedback } from "./feedback.svelte";

  let { version = 0 }: { version?: number } = $props();

  const feedback = new Feedback();
  let status = $state<MetricsStatus | null>(null);
  const outOfDate = $derived(status ? status.stale + status.rules_changed : 0);

  const activities = (n: number) => `${n} ${n === 1 ? "activity" : "activities"}`;

  const summary = $derived.by(() => {
    if (!status) return "";
    if (outOfDate === 0) return "Every activity's metrics are up to date.";
    const why = [
      status.rules_changed ? `${status.rules_changed} from earlier processing rules` : null,
      status.stale ? `${status.stale} waiting after other changes` : null,
    ].filter((w) => w !== null);
    return `${activities(outOfDate)} out of date: ${why.join(", ")}.`;
  });

  $effect(() => {
    void $dataVersion;
    void version;
    if (!inTauri()) return;
    api
      .metricsStatus()
      .then((s) => (status = s))
      .catch((e) => (feedback.error = errorMessage(e)));
  });

  async function recompute(scope: RecomputeScope) {
    if (scope === "all") {
      const all = activities(status?.activities ?? 0);
      if (!(await askConfirm(`Compute the metrics of all ${all} again, out of date or not?`, { action: "Recompute all" }))) return;
    }
    await feedback.run(() => api.recomputeMetrics(scope), "Recomputing in the background.");
  }
</script>

<span class="recompute">
  <span class="row">
    <button disabled={outOfDate === 0} onclick={() => recompute("out_of_date")} title="Compute metrics again for the activities out of date">
      Recompute out of date{outOfDate ? ` (${outOfDate})` : ""}
    </button>
    <button onclick={() => recompute("all")} title="Compute metrics again for every activity in the library">Recompute all</button>
  </span>
  {#if summary}<span class="muted">{summary}</span>{/if}
  {#if feedback.error}<span class="error">{feedback.error}</span>{:else if feedback.message}<span class="muted">{feedback.message}</span>{/if}
</span>

<style>
  .recompute {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
</style>
