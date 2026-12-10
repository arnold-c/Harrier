<script lang="ts">
  // Settings -> Planner: weekly availability & pinned sports, overrides,
  // horizon & ramp limits, RPE-to-%1RM table, test spacing, goals, and templates.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type {
    AvailabilityDay,
    AvailabilityOverride,
    CapacityRecord,
    GoalRow,
    PlannerSettings,
    RpeTableKind,
    SessionTemplate,
    Sport,
    TestScheduleRule,
    WeekdayName,
  } from "../../api/bindings";
  import { bumpData } from "../../state/context";

  const SPORTS: (Sport | "")[] = ["", "bike", "run", "strength", "swim", "row", "ski"];
  const WEEKDAYS: (WeekdayName | "")[] = ["", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

  const RPE_CITATIONS: Record<RpeTableKind, string> = {
    tuchscherer_rts: "Tuchscherer, M. — Reactive Training Systems (RTS) RPE-to-%1RM Table",
    helms_zourdos: "Helms et al. (2016) / Zourdos et al. (2016) — RIR-based RPE Strength Table",
  };

  let settings = $state<PlannerSettings | null>(null);
  let days = $state<AvailabilityDay[]>([]);
  let overrides = $state<AvailabilityOverride[]>([]);
  let schedules = $state<TestScheduleRule[]>([]);
  let goals = $state<GoalRow[]>([]);
  let templates = $state<SessionTemplate[]>([]);
  let capacities = $state<CapacityRecord[]>([]);
  let msg = $state<string | null>(null);

  let newOvDate = $state("");
  let newOvAvail = $state(false);
  let newOvMin = $state(0);

  let newGoalCap = $state("bike_cp_curve");
  let newGoalDate = $state("");
  let newGoalTarget = $state("");
  let newGoalWeight = $state(1.0);

  onMount(async () => {
    if (!inTauri()) return;
    try {
      const [s, av, ts, gl, tpl, caps] = await Promise.all([
        api.plannerSettingsGet(),
        api.availabilityGet(),
        api.testScheduleGet(),
        api.goalsList(),
        api.templatesList(),
        api.capacitiesList(),
      ]);
      settings = s;
      days = av.days;
      overrides = av.overrides;
      schedules = ts;
      goals = gl;
      templates = tpl;
      capacities = caps;
    } catch (e) {
      msg = errorMessage(e);
    }
  });

  async function saveSettings() {
    if (!settings) return;
    try {
      settings = await api.plannerSettingsSet(settings);
      msg = "Planner settings saved.";
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function saveAvailability() {
    try {
      const av = await api.availabilitySetPattern(days);
      days = av.days;
      msg = "Weekly availability saved.";
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function addOverride() {
    if (!newOvDate) return;
    try {
      const av = await api.availabilityAddOverride({
        date: newOvDate,
        available: newOvAvail,
        max_minutes: Number(newOvMin) || 0,
      });
      overrides = av.overrides;
      newOvDate = "";
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function removeOverride(date: string) {
    try {
      const av = await api.availabilityDeleteOverride(date);
      overrides = av.overrides;
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function saveSchedule(rule: TestScheduleRule) {
    try {
      schedules = await api.testScheduleSet(rule);
      msg = `Test schedule saved for ${rule.capacity}.`;
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function addGoal() {
    if (!newGoalDate) return;
    try {
      goals = await api.goalsUpsert({
        id: 0,
        event_id: null,
        date: newGoalDate,
        capacity: newGoalCap,
        target_value: newGoalTarget ? Number(newGoalTarget) : null,
        weight: Number(newGoalWeight) || 1.0,
      });
      newGoalDate = "";
      newGoalTarget = "";
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function deleteGoal(id: number) {
    try {
      goals = await api.goalsDelete(id);
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }

  async function toggleTemplate(t: SessionTemplate) {
    try {
      templates = await api.templatesSetEnabled(t.id, !t.enabled);
      bumpData();
    } catch (e) {
      msg = errorMessage(e);
    }
  }
</script>

<section class="settings-section">
  <h3>Adaptive Training Planner</h3>
  {#if msg}<p class="feedback">{msg}</p>{/if}

  {#if settings}
    <div class="group">
      <h4>Planning Horizon & Limits</h4>
      <div class="grid-form">
        <label>Horizon (days)
          <input type="number" min="7" max="28" bind:value={settings.horizon_days} />
        </label>
        <label>Min sessions / week
          <input type="number" min="1" max="14" bind:value={settings.min_sessions_per_week} />
        </label>
        <label>Max sessions / week
          <input type="number" min="1" max="14" bind:value={settings.max_sessions_per_week} />
        </label>
        <label>Max weekly ramp (ratio, e.g. 1.15)
          <input type="number" step="0.05" min="1.0" max="1.6" bind:value={settings.max_ramp_pct} />
        </label>
        <label>Rules-only target weekly load
          <input type="number" step="10" min="50" max="1200" bind:value={settings.target_weekly_load} />
        </label>
        <label>Solver backend
          <select bind:value={settings.solver_mode}>
            <option value="milp">MILP (good_lp / microlp)</option>
            <option value="beam_search">Pure-Rust beam search</option>
          </select>
        </label>
        <label>Strength RPE-to-%1RM table
          <select bind:value={settings.rpe_table}>
            <option value="tuchscherer_rts">Tuchscherer RTS (Default)</option>
            <option value="helms_zourdos">Helms / Zourdos (2016)</option>
          </select>
        </label>
      </div>
      <p class="cite">{RPE_CITATIONS[settings.rpe_table]}</p>
      <p class="cite">Readiness rules are not medical advice; symptoms always override the plan.</p>
      <button onclick={saveSettings}>Save planner settings</button>
    </div>
  {/if}

  <div class="group">
    <h4>Weekly Availability & Pinned Sports</h4>
    <table>
      <thead>
        <tr>
          <th>Day</th>
          <th>Available</th>
          <th>Max min</th>
          <th>Pinned sport</th>
          <th>Long day</th>
          <th>2nd slot</th>
        </tr>
      </thead>
      <tbody>
        {#each days as d (d.weekday)}
          <tr>
            <td>{d.weekday}</td>
            <td><input type="checkbox" bind:checked={d.available} /></td>
            <td><input type="number" min="0" max="360" step="15" bind:value={d.max_minutes} /></td>
            <td>
              <select
                value={d.pinned_sport ?? ""}
                onchange={(e) => {
                  const v = (e.currentTarget as HTMLSelectElement).value;
                  d.pinned_sport = v ? (v as Sport) : null;
                }}
              >
                {#each SPORTS as sp}
                  <option value={sp}>{sp || "Free choice"}</option>
                {/each}
              </select>
            </td>
            <td><input type="checkbox" bind:checked={d.preferred_long_day} /></td>
            <td><input type="checkbox" bind:checked={d.second_slot} /></td>
          </tr>
        {/each}
      </tbody>
    </table>
    <button onclick={saveAvailability}>Save availability</button>

    <div class="subrow">
      <input type="date" bind:value={newOvDate} />
      <label><input type="checkbox" bind:checked={newOvAvail} /> Available</label>
      <input type="number" min="0" max="360" bind:value={newOvMin} placeholder="Max min" />
      <button onclick={addOverride}>Add date override</button>
    </div>
    {#if overrides.length}
      <ul class="compact">
        {#each overrides as ov (ov.date)}
          <li>
            {ov.date}: {ov.available ? `Available (${ov.max_minutes} min)` : "Unavailable (Rest)"}
            <button onclick={() => removeOverride(ov.date)}>Remove</button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <div class="group">
    <h4>Test Spacing</h4>
    <table>
      <thead>
        <tr>
          <th>Capacity</th>
          <th>Min days</th>
          <th>Max days</th>
          <th>Preferred weekday</th>
          <th>Max SD trigger</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each schedules as sc (sc.capacity)}
          <tr>
            <td>{sc.capacity}</td>
            <td><input type="number" min="7" max="120" bind:value={sc.spacing_days_min} /></td>
            <td><input type="number" min="7" max="180" bind:value={sc.spacing_days_max} /></td>
            <td>
              <select
                value={sc.preferred_weekday ?? ""}
                onchange={(e) => {
                  const v = (e.currentTarget as HTMLSelectElement).value;
                  sc.preferred_weekday = v ? (v as WeekdayName) : null;
                }}
              >
                {#each WEEKDAYS as wd}
                  <option value={wd}>{wd || "Any"}</option>
                {/each}
              </select>
            </td>
            <td>
              <input
                type="number"
                step="1"
                value={sc.max_sd ?? ""}
                onchange={(e) => {
                  const v = (e.currentTarget as HTMLInputElement).value;
                  sc.max_sd = v ? Number(v) : null;
                }}
              />
            </td>
            <td><button onclick={() => saveSchedule(sc)}>Save</button></td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="group">
    <h4>Goals</h4>
    <div class="subrow">
      <select bind:value={newGoalCap}>
        {#each capacities as c (c.key)}
          <option value={c.key}>{c.name}</option>
        {/each}
      </select>
      <input type="date" bind:value={newGoalDate} />
      <input type="number" placeholder="Target" bind:value={newGoalTarget} />
      <input type="number" step="0.1" min="0.1" max="5" bind:value={newGoalWeight} />
      <button onclick={addGoal}>Add goal</button>
    </div>
    {#if goals.length}
      <ul class="compact">
        {#each goals as g (g.id)}
          <li>
            {g.capacity} on {g.date ?? "event"} {g.target_value ? `-> ${g.target_value}` : ""} (weight {g.weight})
            <button onclick={() => deleteGoal(g.id)}>Delete</button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>

  <div class="group">
    <h4>Session Template Library</h4>
    <table>
      <thead>
        <tr>
          <th>Enabled</th>
          <th>Template</th>
          <th>Sport</th>
          <th>Min</th>
          <th>Aerobic / Legs / Upper</th>
          <th>Type</th>
        </tr>
      </thead>
      <tbody>
        {#each templates as t (t.id)}
          <tr>
            <td>
              <input
                type="checkbox"
                checked={t.enabled}
                disabled={t.id === "rest"}
                onchange={() => toggleTemplate(t)}
              />
            </td>
            <td>{t.name}</td>
            <td>{t.sport ?? "—"}</td>
            <td>{t.length_min}</td>
            <td>{t.tags.aerobic} / {t.tags.legs} / {t.tags.upper_body}</td>
            <td>{t.test_of ? `Test (${t.test_of})` : t.is_key ? "Key" : "Standard"}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
</section>

<style>
  .settings-section {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .group h4 {
    margin: 0;
  }
  .grid-form {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px 12px;
  }
  .grid-form label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 0.85rem;
  }
  .cite {
    margin: 0;
    font-size: 0.78rem;
    color: var(--muted);
  }
  .feedback {
    margin: 0;
    font-size: 0.85rem;
    color: var(--accent, #4e79a7);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 0.84rem;
  }
  th,
  td {
    border: 1px solid var(--border);
    padding: 4px 6px;
    text-align: left;
  }
  .subrow {
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .compact {
    margin: 0;
    padding-left: 18px;
    font-size: 0.84rem;
  }
</style>
