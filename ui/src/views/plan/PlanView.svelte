<script lang="ts">
  // Plan tab: training plans and templates (PlansPanel), then the adaptive
  // planner's 14-day colour-coded strip with pinned vs solver-chosen distinction,
  // test/goal markers, day reason inspector + swap/skip, capacity forecast chart
  // with epoch confirm/dismiss, and prediction-vs-actual calibration chart.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type {
    BacktestReport,
    CapacityRecord,
    CapacitySeries,
    EpochStatus,
    GoalRow,
    PlannedDay,
    SessionTemplate,
    TodayPlan,
  } from "../../api/bindings";
  import { drawCapacityForecast, drawPredictionActual } from "../../charts/planner";
  import { openSettings } from "../../app/settings";
  import { SPORT_COLOURS } from "../../lib/format";
  import { bumpData, dataVersion } from "../../state/context";
  import PlansPanel from "../plans/PlansPanel.svelte";

  let todayPlan = $state<TodayPlan | null>(null);
  let capacities = $state<CapacityRecord[]>([]);
  let selectedCap = $state("bike_cp_curve");
  let capSeries = $state<CapacitySeries | null>(null);
  let templates = $state<SessionTemplate[]>([]);
  let goals = $state<GoalRow[]>([]);
  let selectedDay = $state<PlannedDay | null>(null);
  let backtest = $state<BacktestReport | null>(null);
  let busy = $state(false);
  let statusMsg = $state<string | null>(null);
  let err = $state<string | null>(null);

  let forecastEl = $state<HTMLElement>();
  let calibEl = $state<HTMLElement>();

  const goalDates = $derived(new Set(goals.map((g) => g.date).filter((d): d is string => d !== null)));

  $effect(() => {
    void $dataVersion;
    if (!inTauri()) return;
    Promise.all([
      api.planToday(null),
      api.capacitiesList(),
      api.templatesList(),
      api.goalsList(),
    ])
      .then(([tp, caps, tpls, gls]) => {
        todayPlan = tp;
        capacities = caps;
        templates = tpls.filter((t) => t.enabled);
        goals = gls;
        if (!selectedDay || !tp.plan.days.some((d) => d.date === selectedDay!.date)) {
          selectedDay = tp.session ?? tp.plan.days[0] ?? null;
        } else {
          selectedDay = tp.plan.days.find((d) => d.date === selectedDay!.date) ?? null;
        }
        err = null;
      })
      .catch((e) => (err = errorMessage(e)));
  });

  $effect(() => {
    void $dataVersion;
    const cap = selectedCap;
    if (!inTauri() || !cap) return;
    api
      .capacitiesGet(cap, null, null, true)
      .then((s) => (capSeries = s))
      .catch((e) => (err = errorMessage(e)));
  });

  $effect(() => {
    if (forecastEl && capSeries) {
      drawCapacityForecast(forecastEl, capSeries, forecastEl.clientWidth || 560, 260);
    }
    if (calibEl && capSeries) {
      drawPredictionActual(calibEl, capSeries, calibEl.clientWidth || 380, 260);
    }
  });

  async function reSolve() {
    busy = true;
    statusMsg = "Solving 14-day plan…";
    try {
      await api.planSolve(null, null, null);
      statusMsg = "Plan solve queued.";
      setTimeout(bumpData, 400);
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  /** Puts suggestions from `from` to `to` on the calendar. */
  async function accept(from: string, to: string) {
    busy = true;
    try {
      const placed = await api.planAccept(from, to);
      statusMsg = placed.length ? `Put ${placed.length} workout${placed.length === 1 ? "" : "s"} on the calendar.` : "Nothing new to put on the calendar.";
      bumpData();
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function refitModel() {
    busy = true;
    statusMsg = `Refitting ${selectedCap}…`;
    try {
      await api.modelRefit(selectedCap);
      statusMsg = "Model refit queued.";
      setTimeout(bumpData, 600);
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function runBacktestNow() {
    busy = true;
    statusMsg = `Running walk-forward backtest on ${selectedCap}…`;
    try {
      backtest = await api.backtestRun(selectedCap, null, null);
      statusMsg = backtest.summary;
      bumpData();
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function swapSelected(templateId: string) {
    if (!selectedDay) return;
    busy = true;
    try {
      await api.planSwapDay(selectedDay.date, templateId);
      bumpData();
    } catch (e) {
      err = errorMessage(e);
    } finally {
      busy = false;
    }
  }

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

<div class="plan-page">
  <PlansPanel />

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
      <button disabled={busy} onclick={reSolve} title="Planned workouts on the calendar stay fixed; the planner fills the rest">Re-plan</button>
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

  <!-- 14-day colour-coded strip -->
  {#if todayPlan}
    <section class="strip">
      {#each todayPlan.plan.days as day (day.date)}
        {@const colour = day.sport ? SPORT_COLOURS[day.sport] : "#8d99ae"}
        <button
          class="day-card"
          class:selected={selectedDay?.date === day.date}
          class:pinned={day.pinned}
          class:solver={!day.pinned}
          class:committed={day.committed}
          style:--sport-colour={colour}
          onclick={() => (selectedDay = day)}
        >
          <div class="day-top">
            <span class="wd">{weekdayLabel(day.date)}</span>
            <span class="dt">{day.date.slice(5)}</span>
          </div>
          <div class="day-name">{day.template_name}</div>
          {#if day.secondary_template_name}
            <div class="day-sec">+ {day.secondary_template_name}</div>
          {/if}
          <div class="day-foot">
            <span class="load">{Math.round(day.predicted_load.tss)} TSS</span>
            <span class="tags">
              {#if day.is_test}<span class="tag test">TEST</span>{/if}
              {#if goalDates.has(day.date)}<span class="tag goal">GOAL</span>{/if}
              {#if day.pinned}<span class="tag pin">PIN</span>{/if}
            </span>
          </div>
        </button>
      {/each}
    </section>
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
      <label>
        Capacity:
        <select bind:value={selectedCap}>
          {#each capacities as cap (cap.key)}
            <option value={cap.key}>{cap.name} ({cap.unit})</option>
          {/each}
        </select>
      </label>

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
        <h4>Capacity forecast (mean ± 80% range)</h4>
        <div class="chart-host" bind:this={forecastEl}></div>
      </div>
      <div class="chart-card">
        <h4>Prediction vs actual (RPE-coloured)</h4>
        <div class="chart-host" bind:this={calibEl}></div>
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
  .plan-page {
    padding: 16px;
    overflow: auto;
    height: 100%;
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
  .strip {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 8px;
  }
  .day-card {
    text-align: left;
    padding: 8px 10px;
    border-radius: 6px;
    border: 1px solid var(--border);
    border-top: 4px solid var(--sport-colour);
    background: var(--bg);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .day-card.pinned {
    border-style: solid;
    border-width: 1px;
    border-top-width: 4px;
  }
  .day-card.solver {
    border-style: dashed;
    border-top-style: solid;
    border-top-width: 4px;
  }
  .day-card.selected {
    outline: 2px solid var(--accent, #4e79a7);
    outline-offset: 1px;
  }
  .day-top,
  .day-foot {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 0.76rem;
    color: var(--muted);
  }
  .day-name {
    font-weight: 600;
    font-size: 0.86rem;
    line-height: 1.25;
  }
  .day-sec {
    font-size: 0.76rem;
    color: var(--muted);
  }
  .tags {
    display: flex;
    gap: 3px;
  }
  .tag {
    font-size: 0.65rem;
    font-weight: 600;
    padding: 1px 4px;
    border-radius: 3px;
  }
  .tag.test {
    background: #e15759;
    color: #fff;
  }
  .tag.goal {
    background: #59a14f;
    color: #fff;
  }
  .tag.pin {
    background: rgba(78, 121, 167, 0.18);
    color: #4e79a7;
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
  }
  .chart-card h4 {
    margin: 0 0 8px 0;
    font-size: 0.9rem;
  }
  .chart-host {
    width: 100%;
    height: 260px;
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
