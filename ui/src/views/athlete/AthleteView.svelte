<script lang="ts">
  // Athlete tab: profile, body metrics (entry, CSV import, trend), and the
  // timelines of thresholds and zone sets.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Athlete, BodyMetric } from "../../api/client";
  import { fromKg, isoDate, toKg, weight } from "../../lib/format";
  import { makeContext } from "../../layout/context";
  import Tile from "../../layout/Tile.svelte";
  import { bumpData, dataVersion, rolling, units } from "../../state/context";
  import BodyCsvImport from "./BodyCsvImport.svelte";
  import Thresholds from "./Thresholds.svelte";
  import ZoneSets from "./ZoneSets.svelte";

  let athlete = $state<Athlete | null>(null);
  let recent = $state<BodyMetric[]>([]);
  let weightText = $state("");
  let weightDate = $state(isoDate(new Date()));
  let defaultWeight = $state("");
  let importing = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    void $dataVersion;
    if (!inTauri()) return;
    api.athleteGet().then((a) => {
      athlete = a;
      defaultWeight = a.default_weight_kg ? fromKg(a.default_weight_kg, $units).toFixed(1) : "";
    });
    api.bodyMetricsList([], rolling("3m").range.from, null).then((m) => (recent = m.reverse()));
  });

  async function saveProfile() {
    if (!athlete) return;
    try {
      const kg = defaultWeight.trim() ? toKg(Number(defaultWeight), $units) : null;
      await api.athleteUpdate({ ...athlete, default_weight_kg: kg });
      await api.settingsSet("units", athlete.units_pref);
      units.set(athlete.units_pref === "imperial" ? "imperial" : "metric");
      bumpData();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function addWeight() {
    const v = Number(weightText.replace(",", "."));
    if (!Number.isFinite(v) || v <= 0) return;
    try {
      await api.bodyMetricsUpsert({ id: null, date: weightDate, time: null, kind: "weight", value: toKg(v, $units), unit: "kg", source: "manual" });
      weightText = "";
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function remove(m: BodyMetric) {
    if (m.id) {
      await api.bodyMetricsDelete(m.id);
      bumpData();
    }
  }

  const trendTile = { id: "weight", x: 0, y: 0, w: 12, h: 5, chart: "weight-trend", config: { kind: "weight", smoothing_days: 7 } };
  const trendCtx = $derived(makeContext({ activity: null, range: rolling("12m").range, season: null }));
</script>

<div class="athlete">
  {#if error}<p class="error">{error}</p>{/if}
  <div class="cols">
    <section class="panel">
      <h3>Profile</h3>
      {#if athlete}
        <div class="form">
          <label>Name <input bind:value={athlete.name} /></label>
          <label>Sex
            <select bind:value={athlete.sex}>
              <option value={null}>–</option>
              <option value="female">Female</option>
              <option value="male">Male</option>
            </select>
          </label>
          <label>Birth year <input type="number" bind:value={athlete.birth_year} /></label>
          <label>Default weight ({$units === "imperial" ? "lb" : "kg"}) <input bind:value={defaultWeight} /></label>
          <label>Units
            <select bind:value={athlete.units_pref}>
              <option value="metric">Metric</option>
              <option value="imperial">Imperial</option>
            </select>
          </label>
          <div class="row"><span class="grow"></span><button class="primary" onclick={saveProfile}>Save profile</button></div>
        </div>
      {/if}
    </section>

    <section class="panel">
      <div class="row"><h3 class="grow">Body metrics</h3><button onclick={() => (importing = true)}>Import CSV…</button></div>
      <div class="row">
        <input type="date" bind:value={weightDate} />
        <input placeholder={`Weight (${$units === "imperial" ? "lb" : "kg"})`} bind:value={weightText} inputmode="decimal" onkeydown={(e) => e.key === "Enter" && addWeight()} />
        <button class="primary" onclick={addWeight}>Add</button>
      </div>
      <div class="scroll">
        <table>
          <tbody>
            {#each recent as m (m.id)}
              <tr>
                <td>{m.date}</td>
                <td>{m.kind.replace("_", " ")}</td>
                <td class="num">{m.kind === "weight" ? weight(m.value, $units) : `${m.value} ${m.unit}`}</td>
                <td class="muted">{m.source}</td>
                <td><button class="danger" onclick={() => remove(m)}>✕</button></td>
              </tr>
            {:else}
              <tr><td class="muted">No entries in the last three months.</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>
  </div>

  <section class="panel trend">
    {#key $dataVersion + $units}
      <Tile tile={trendTile} ctx={trendCtx} version={$dataVersion} />
    {/key}
  </section>

  <div class="cols">
    <section class="panel"><Thresholds /></section>
    <section class="panel"><ZoneSets /></section>
  </div>
</div>

{#if importing}
  <BodyCsvImport onclose={() => (importing = false)} />
{/if}

<style>
  .athlete {
    padding: 8px;
    height: 100%;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .cols {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }
  section {
    padding: 8px 12px;
  }
  h3 {
    margin: 4px 0 8px;
  }
  .form {
    display: grid;
    gap: 6px;
  }
  .form label {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 8px;
    align-items: center;
  }
  .scroll {
    max-height: 220px;
    overflow: auto;
    margin-top: 6px;
  }
  .trend {
    position: relative;
    height: 280px;
  }
</style>
