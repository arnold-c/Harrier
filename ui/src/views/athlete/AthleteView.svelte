<script lang="ts">
  // Athlete tab: who the athlete is (edited in the athlete settings), body
  // metrics (entry, CSV import, trend), and the timelines of thresholds and
  // zone sets.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Athlete, BodyMetric } from "../../api/client";
  import { athleteFocus, athleteSettingsOpen, bodyImportOpen } from "../../app/athlete";
  import { heightText, isoDate, toKg, weight } from "../../lib/format";
  import { makeContext } from "../../layout/context";
  import Tile from "../../layout/Tile.svelte";
  import { bumpData, dataVersion, rolling, units } from "../../state/context";
  import Thresholds from "./Thresholds.svelte";
  import ZoneSets from "./ZoneSets.svelte";

  let athlete = $state<Athlete | null>(null);
  let recent = $state<BodyMetric[]>([]);
  let weightText = $state("");
  let weightDate = $state(isoDate(new Date()));
  let error = $state<string | null>(null);
  let thresholdsPanel = $state<HTMLElement>();
  let flash = $state(false);

  // Brought here by Athlete → Edit Thresholds…; zone focus is ZoneSets'.
  $effect(() => {
    if ($athleteFocus?.section !== "thresholds" || !thresholdsPanel) return;
    athleteFocus.set(null);
    thresholdsPanel.scrollIntoView({ behavior: "smooth", block: "start" });
    flash = true;
    setTimeout(() => (flash = false), 1200);
  });

  $effect(() => {
    void $dataVersion;
    if (!inTauri()) return;
    api.athleteGet().then((a) => (athlete = a));
    api.bodyMetricsList([], rolling("3m").range.from, null).then((m) => (recent = m.reverse()));
  });

  /** The profile in one line, such as "Female · born 1990 · 170 cm". */
  const details = $derived.by(() => {
    if (!athlete) return "";
    const height = heightText(athlete.height_cm, $units);
    return [
      athlete.sex ? athlete.sex.charAt(0).toUpperCase() + athlete.sex.slice(1) : null,
      athlete.birth_year ? `born ${athlete.birth_year}` : null,
      height ? `${height}${$units === "metric" ? " cm" : ""}` : null,
      athlete.default_weight_kg ? `default weight ${weight(athlete.default_weight_kg, $units)}` : null,
    ]
      .filter(Boolean)
      .join(" · ");
  });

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
  <section class="panel row profile">
    <h2>{athlete?.name ?? ""}</h2>
    <span class="muted grow">{details || "Add sex, birth year and height in the athlete settings."}</span>
    <button onclick={() => athleteSettingsOpen.set(true)}>Athlete settings…</button>
  </section>

  <div class="cols">
    <section class="panel">
      <div class="row"><h3 class="grow">Body metrics</h3><button onclick={() => bodyImportOpen.set(true)}>Import CSV…</button></div>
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

    <section class="panel trend">
      {#key $dataVersion + $units}
        <Tile tile={trendTile} ctx={trendCtx} version={$dataVersion} />
      {/key}
    </section>
  </div>

  <div class="cols">
    <section class="panel" class:flash bind:this={thresholdsPanel}><Thresholds /></section>
    <section class="panel"><ZoneSets /></section>
  </div>
</div>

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
  .profile h2 {
    margin: 0;
    font-size: calc(16px * var(--font-scale, 1));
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
  .flash {
    outline: 2px solid var(--accent);
    transition: outline-color 0.6s;
  }
</style>
