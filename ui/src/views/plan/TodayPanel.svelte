<script lang="ts">
  // Compact Today panel shown at the top of the Calendar and Activities tabs:
  // tomorrow's session, targets, binding reason, readiness badge, and Swap / Skip.
  // Nothing while the adaptive planner is off.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { ReadinessBand, SessionTemplate, TodayPlan } from "../../api/bindings";
  import { SPORT_COLOURS } from "../../lib/format";
  import { bumpData, dataVersion, selectedPages, tab } from "../../state/context";
  import { plannerPrefs } from "../../state/planner";

  let data = $state<TodayPlan | null>(null);
  let templates = $state<SessionTemplate[]>([]);
  let swapping = $state(false);
  let busy = $state(false);
  let err = $state<string | null>(null);

  const BAND_LABELS: Record<ReadinessBand, string> = {
    insufficient_data: "Baseline building",
    normal: "Readiness normal",
    caution: "Readiness caution",
    strained: "Readiness strained",
  };

  $effect(() => {
    void $dataVersion;
    data = null;
    if (!inTauri() || !$plannerPrefs.adaptive) return;
    Promise.all([api.planToday(null), api.templatesList()])
      .then(([p, t]) => {
        data = p;
        templates = t.filter((x) => x.enabled);
        err = null;
      })
      .catch((e) => (err = errorMessage(e)));
  });

  async function swapTo(templateId: string) {
    if (!data?.session) return;
    busy = true;
    try {
      await api.planSwapDay(data.session.date, templateId);
      swapping = false;
      bumpData();
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

{#if !$plannerPrefs.adaptive}
  <!-- The adaptive planner is off. -->
{:else if data?.session}
  {@const s = data.session}
  <section class="today-panel">
    <div class="left">
      <span class="badge sport" style:background={s.sport ? SPORT_COLOURS[s.sport] : "#7f8c8d"}>
        {s.sport ?? "rest"}
      </span>
      <div class="copy">
        <div class="headline">
          <strong>Tomorrow ({s.date}): {s.template_name}</strong>
          {#if s.is_test}<span class="pill test">TEST</span>{/if}
          {#if s.pinned}<span class="pill pinned">PINNED</span>{/if}
          <span class="pill readiness {data.readiness_band}">{BAND_LABELS[data.readiness_band]}</span>
        </div>
        <div class="meta">
          <span>{s.predicted_load.target_summary}</span>
          <span>·</span>
          <span>Predicted load {Math.round(s.predicted_load.tss)}</span>
          {#if s.explanation.binding_constraint}
            <span>·</span>
            <span class="reason">{s.explanation.binding_constraint}</span>
          {/if}
        </div>
      </div>
    </div>

    <div class="actions">
      {#if swapping}
        <select
          disabled={busy}
          onchange={(e) => {
            const v = (e.currentTarget as HTMLSelectElement).value;
            if (v) swapTo(v);
          }}
        >
          <option value="">Choose session…</option>
          {#each templates as t (t.id)}
            <option value={t.id} selected={t.id === s.template_id}>{t.name}</option>
          {/each}
        </select>
        <button onclick={() => (swapping = false)}>Cancel</button>
      {:else}
        <button disabled={busy} onclick={() => (swapping = true)}>Swap</button>
        <button disabled={busy || s.template_id === "rest"} onclick={() => swapTo("rest")}>Skip</button>
        <button
          onclick={() => {
            selectedPages.update((m) => ({ ...m, plan: "adaptive" }));
            tab.set("plan");
          }}>Adaptive plan</button
        >
      {/if}
    </div>
  </section>
{:else if err}
  <div class="today-err">{err}</div>
{/if}

<style>
  .today-panel {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-subtle, rgba(128, 128, 128, 0.06));
    font-size: 0.88rem;
  }
  .left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .copy {
    min-width: 0;
  }
  .headline {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    color: var(--muted);
    font-size: 0.8rem;
  }
  .reason {
    color: var(--fg);
  }
  .badge.sport {
    color: #fff;
    font-size: 0.72rem;
    font-weight: 600;
    text-transform: uppercase;
    padding: 2px 7px;
    border-radius: 4px;
    flex-shrink: 0;
  }
  .pill {
    font-size: 0.7rem;
    padding: 1px 6px;
    border-radius: 999px;
    border: 1px solid var(--border);
  }
  .pill.test {
    background: #e15759;
    color: #fff;
    border-color: transparent;
    font-weight: 600;
  }
  .pill.pinned {
    background: rgba(78, 121, 167, 0.16);
    color: #4e79a7;
    border-color: #4e79a7;
  }
  .pill.readiness.normal {
    color: #2e7d32;
    border-color: #2e7d32;
  }
  .pill.readiness.caution {
    color: #b26a00;
    border-color: #b26a00;
  }
  .pill.readiness.strained {
    color: #c62828;
    border-color: #c62828;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }
  .today-err {
    padding: 6px 12px;
    color: #c62828;
    font-size: 0.8rem;
  }
</style>
