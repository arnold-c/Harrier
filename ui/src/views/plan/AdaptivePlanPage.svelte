<script lang="ts">
  // The adaptive plan: its calendar two weeks or a month at a time, with
  // pinned vs solver-chosen days, test and goal markers; the selected day's
  // targets and reasons with swap/skip; the capacity forecast under the plan
  // with epoch confirm/dismiss; and prediction-vs-actual calibration.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { BacktestReport, CapacitySeries, EpochStatus, GoalRow, PlannedDay, SessionTemplate, TodayPlan } from "../../api/bindings";
  import { openSettings } from "../../app/settings";
  import type { Span } from "../../lib/calendar";
  import { solveDays, type CalendarEntry } from "../../lib/plan-calendar";
  import { bumpData, dataVersion } from "../../state/context";
  import CapacityPicker from "./CapacityPicker.svelte";
  import ForecastChart from "./ForecastChart.svelte";
  import PlanCalendar from "./PlanCalendar.svelte";
  import { selectedCapacity } from "./capacity";

  let todayPlan = $state<TodayPlan | null>(null);
  let capSeries = $state<CapacitySeries | null>(null);
  let templates = $state<SessionTemplate[]>([]);
  let goals = $state<GoalRow[]>([]);
  let selectedDay = $state<PlannedDay | null>(null);
  let backtest = $state<BacktestReport | null>(null);
  let busy = $state(false);
  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);
  // Four weeks from this one hold the planner's horizon.
  let span = $state<Span>("4w");
  let anchor = $state("");

  const home = $derived(todayPlan?.plan.horizon_start ?? todayPlan?.date ?? "");

  $effect(() => {
    void $dataVersion;
    if (!inTauri()) return;
    Promise.all([api.planToday(null), api.templatesList(), api.goalsList()])
      .then(([tp, tpls, gls]) => {
        todayPlan = tp;
        templates = tpls.filter((t) => t.enabled);
        goals = gls;
        anchor ||= tp.plan.days[0]?.date ?? tp.date;
        const keep = selectedDay && tp.plan.days.find((d) => d.date === selectedDay!.date);
        selectedDay = keep ?? tp.session ?? tp.plan.days[0] ?? null;
        err = null;
      })
      .catch((e) => (err = errorMessage(e)));
  });

  $effect(() => {
    void $dataVersion;
    const cap = $selectedCapacity;
    if (!inTauri() || !cap) return;
    api
      .capacitiesGet(cap, null, null, true)
      .then((s) => (capSeries = s))
      .catch((e) => (err = errorMessage(e)));
  });

  const entries = $derived<CalendarEntry[]>(
    (todayPlan?.plan.days ?? []).map((day) => ({
      key: day.date,
      date: day.date,
      label: day.template_name,
      sub: day.secondary_template_name ? `+ ${day.secondary_template_name}` : undefined,
      detail: `${Math.round(day.predicted_load.tss)} TSS`,
      sport: day.sport,
      dashed: !day.pinned,
      title: `${day.template_name}: ${day.predicted_load.target_summary}`,
      tags: [
        ...(day.is_test ? [{ text: "TEST", kind: "test" }] : []),
        ...(day.pinned ? [{ text: "PIN", kind: "pin" }] : []),
      ],
    })),
  );

  /** Runs `f` with the page busy, showing `start` while it runs and any error after. */
  async function act(start: string | null, f: () => Promise<void>) {
    busy = true;
    if (start) statusMsg = start;
    try {
      await f();
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  const reSolve = () =>
    act(solveDays(span) ? `Solving a ${solveDays(span)}-day plan…` : "Solving the plan…", async () => {
      await api.planSolve(null, solveDays(span), null);
      statusMsg = "Plan solve queued.";
      setTimeout(bumpData, 400);
    });

  /** Puts suggestions from `from` to `to` on the calendar. */
  const accept = (from: string, to: string) =>
    act(null, async () => {
      const placed = await api.planAccept(from, to);
      statusMsg = placed.length ? `Put ${placed.length} workout${placed.length === 1 ? "" : "s"} on the calendar.` : "Nothing new to put on the calendar.";
      bumpData();
    });

  const refitModel = () =>
    act(`Refitting ${$selectedCapacity}…`, async () => {
      await api.modelRefit($selectedCapacity);
      statusMsg = "Model refit queued.";
      setTimeout(bumpData, 600);
    });

  const runBacktestNow = () =>
    act(`Running walk-forward backtest on ${$selectedCapacity}…`, async () => {
      backtest = await api.backtestRun($selectedCapacity, null, null);
      statusMsg = backtest.summary;
      bumpData();
    });

  const swapSelected = (templateId: string) =>
    act(null, async () => {
      if (!selectedDay) return;
      await api.planSwapDay(selectedDay.date, templateId);
      bumpData();
    });

  async function reviewEpoch(epochId: number, status: EpochStatus) {
    try {
      await api.epochSetStatus(epochId, status);
      bumpData();
    } catch (e) {
      err = errorMessage(e);
    }
  }

  function weekdayLabel(iso: string): string {
    const [y, m, d] = iso.split("-").map(Number);
    return new Date(y, m - 1, d).toLocaleDateString(undefined, { weekday: "short" });
  }
</script>

<div class="adaptive">
  <header class="bar">
    <div>
      <h2>Adaptive Training Plan</h2>
      {#if todayPlan}
        <span class="muted">
          Model: {todayPlan.plan.model_version} · Readiness: {todayPlan.readiness_band.replace("_", " ")} ·
          Adherence: {Math.round(todayPlan.adherence.adherence_rate * 100)}% ({todayPlan.adherence.followed_days}/{todayPlan.adherence.total_days})
        </span>
      {/if}
    </div>
    <div class="bar-actions">
      <button
        disabled={busy}
        onclick={reSolve}
        title={solveDays(span) ? "Plan four weeks. Planned workouts on the calendar stay fixed; the planner fills the rest" : "Planned workouts on the calendar stay fixed; the planner fills the rest"}
        >Re-plan</button
      >
      {#if todayPlan?.plan.days.length}
        <button
          disabled={busy}
          title="Put the suggested sessions on the calendar as planned workouts"
          onclick={() => accept(todayPlan!.plan.days[0].date, todayPlan!.plan.days[todayPlan!.plan.days.length - 1].date)}
        >
          Put on calendar
        </button>
      {/if}
      <button disabled={busy} onclick={refitModel}>Refit model</button>
      <button disabled={busy} onclick={runBacktestNow}>Run backtest</button>
      <button onclick={() => openSettings("planner")}>Planner settings…</button>
    </div>
  </header>

  {#if err}<p class="err">{err}</p>{/if}
  {#if statusMsg}<p class="status">{statusMsg}</p>{/if}
  {#if todayPlan?.plan.notes.length}
    <div class="notes">
      {#each todayPlan.plan.notes as note}
        <span>{note}</span>
      {/each}
    </div>
  {/if}

  {#if todayPlan && anchor}
    <PlanCalendar
      {entries}
      marks={goals
        .filter((g) => g.date)
        .map((g) => ({ date: g.date!, text: `Goal${g.target_value !== null ? ` ${Math.round(g.target_value)}` : ""} · ${g.capacity}`, strong: true }))}
      bind:span
      bind:anchor
      {home}
      homeLabel="Plan start"
      selected={selectedDay?.date ?? null}
      onselect={(e) => (selectedDay = todayPlan?.plan.days.find((d) => d.date === e.date) ?? null)}
    />
  {/if}

  <!-- Selected day inspector -->
  {#if selectedDay}
    <section class="inspector">
      <div class="ins-head">
        <div>
          <h3>
            {weekdayLabel(selectedDay.date)} {selectedDay.date} — {selectedDay.template_name}
            {#if selectedDay.committed}<span class="tag committed">Committed</span>{/if}
          </h3>
          <p class="targets">{selectedDay.predicted_load.target_summary}</p>
        </div>
        <div class="swap-box">
          <label>
            Swap day:
            <select
              disabled={busy}
              onchange={(e) => {
                const v = (e.currentTarget as HTMLSelectElement).value;
                if (v) swapSelected(v);
              }}
            >
              {#each templates as t (t.id)}
                <option value={t.id} selected={t.id === selectedDay.template_id}>{t.name}</option>
              {/each}
            </select>
          </label>
          <button disabled={busy || selectedDay.template_id === "rest"} onclick={() => swapSelected("rest")}>
            Skip (Rest)
          </button>
          <button
            disabled={busy || selectedDay.template_id === "rest" || selectedDay.template_id.startsWith("planned:")}
            title="Put this day's session on the calendar"
            onclick={() => accept(selectedDay!.date, selectedDay!.date)}
          >
            Put on calendar
          </button>
        </div>
      </div>

      <div class="reasons">
        {#if selectedDay.explanation.binding_constraint}
          <p><strong>Binding constraint:</strong> {selectedDay.explanation.binding_constraint}</p>
        {/if}
        <ul>
          {#each selectedDay.explanation.applied_rules as rule}
            <li>{rule}</li>
          {/each}
        </ul>
      </div>
    </section>
  {/if}

  <!-- Capacity forecast & Prediction-vs-Actual charts -->
  <section class="charts-section">
    <div class="charts-bar">
      <CapacityPicker />

      {#if capSeries?.epochs.some((e) => e.status === "proposed")}
        <div class="epoch-alerts">
          {#each capSeries.epochs.filter((e) => e.status === "proposed") as ep (ep.id)}
            <span class="epoch-chip">
              Detected change on {ep.start_date} ({Math.round(ep.probability * 100)}%)
              <button onclick={() => reviewEpoch(ep.id, "confirmed")}>Confirm</button>
              <button onclick={() => reviewEpoch(ep.id, "dismissed")}>Dismiss</button>
            </span>
          {/each}
        </div>
      {/if}
    </div>

    <div class="chart-grid">
      <div class="chart-card">
        <h4>Capacity forecast under this plan (mean ± 80% range)</h4>
        <ForecastChart series={capSeries} />
      </div>
      <div class="chart-card">
        <h4>Prediction vs actual (RPE-coloured)</h4>
        <ForecastChart series={capSeries} kind="calibration" />
      </div>
    </div>
  </section>

  <!-- Backtest summary table if run -->
  {#if backtest}
    <section class="bt-panel">
      <h4>Backtest model comparison — {backtest.capacity}</h4>
      <p class="muted">{backtest.summary}</p>
      <table>
        <thead>
          <tr>
            <th>Model</th>
            <th>Log loss</th>
            <th>MAE</th>
            <th>Bias</th>
            <th>80% coverage</th>
            <th>Bound agreement</th>
            <th>Exact / Bounded</th>
          </tr>
        </thead>
        <tbody>
          {#each backtest.scores as sc (sc.model_name)}
            <tr class:winner={sc.model_name === backtest.selected_model}>
              <td>{sc.model_name}</td>
              <td>{Number.isFinite(sc.mean_log_loss) ? sc.mean_log_loss.toFixed(3) : "—"}</td>
              <td>{Number.isFinite(sc.mae) ? sc.mae.toFixed(1) : "—"}</td>
              <td>{Number.isFinite(sc.bias) ? sc.bias.toFixed(1) : "—"}</td>
              <td>{Math.round(sc.coverage_80 * 100)}%</td>
              <td>{Math.round(sc.bound_agreement * 100)}%</td>
              <td>{sc.n_exact} / {sc.n_bounded}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/if}
</div>

<style>
  .adaptive {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .bar h2 {
    margin: 0;
  }
  .bar-actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .muted {
    color: var(--muted);
    font-size: 0.85rem;
  }
  .err {
    color: #c62828;
    margin: 0;
  }
  .status {
    color: var(--accent, #4e79a7);
    margin: 0;
    font-size: 0.85rem;
  }
  .notes {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 12px;
    border-left: 3px solid #f28e2b;
    background: rgba(242, 142, 43, 0.08);
    font-size: 0.84rem;
  }
  .tag {
    font-size: 0.65rem;
    font-weight: 600;
    padding: 1px 4px;
    border-radius: 3px;
  }
  .tag.committed {
    background: rgba(89, 161, 79, 0.18);
    color: #2e7d32;
    margin-left: 6px;
  }
  .inspector {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px 14px;
  }
  .ins-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
    flex-wrap: wrap;
  }
  .ins-head h3 {
    margin: 0 0 4px 0;
  }
  .targets {
    margin: 0;
    color: var(--muted);
    font-size: 0.88rem;
  }
  .swap-box {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .reasons ul {
    margin: 6px 0 0 0;
    padding-left: 18px;
    font-size: 0.85rem;
  }
  .charts-section {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .charts-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .epoch-alerts {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .epoch-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border-radius: 6px;
    background: rgba(242, 142, 43, 0.14);
    font-size: 0.8rem;
  }
  .chart-grid {
    display: grid;
    grid-template-columns: 1.4fr 1fr;
    gap: 12px;
  }
  .chart-card {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 10px 12px;
    min-width: 0;
  }
  .chart-card h4 {
    margin: 0 0 8px 0;
    font-size: 0.9rem;
  }
  .bt-panel table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.85rem;
  }
  .bt-panel th,
  .bt-panel td {
    border: 1px solid var(--border);
    padding: 5px 8px;
    text-align: left;
  }
  .bt-panel tr.winner {
    background: rgba(89, 161, 79, 0.12);
    font-weight: 600;
  }
</style>
