<script lang="ts">
  // Units: the general system, and overrides for sports and sub-sports,
  // such as metric everywhere but pounds for strength training.
  import type { Sport } from "../../api/client";
  import { setUnitOverride, setUnits } from "../../lib/display";
  import { SPORT_LABELS, SUB_SPORTS, subSportKey, subSportLabel } from "../../lib/format";
  import type { Units } from "../../lib/format";
  import { overrideFor } from "../../lib/units";
  import { sportUnits, unitPrefs } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  const SPORTS = Object.keys(SPORT_LABELS) as Sport[];
  const UNIT_LABELS: Record<Units, string> = { metric: "Metric", imperial: "Imperial" };
  /** The select value for no override: inherit from the sport or the general units. */
  const INHERIT = "";

  let newSport = $state<Sport>("strength");
  let newSub = $state("");
  let newUnits = $state<Units>("imperial");

  const subOverrides = (sport: Sport) => $unitPrefs.overrides.filter((o) => o.sport === sport && o.sub_sport !== null);

  function save(sport: Sport, sub: string | null, value: string) {
    void feedback.run(() => setUnitOverride(sport, sub, value === INHERIT ? null : (value as Units)), "Saved.");
  }

  function addSubSport() {
    const sub = subSportKey(newSub);
    if (!sub) return;
    save(newSport, sub, newUnits);
    newSub = "";
  }
</script>

<!-- `from` names where the units come from without an override: "general" or the sport. -->
{#snippet unitsSelect(label: string, from: string, inherited: Units, value: Units | undefined, onchange: (v: string) => void)}
  <select aria-label={`Units for ${label}`} value={value ?? INHERIT} onchange={(e) => onchange((e.target as HTMLSelectElement).value)}>
    <option value={INHERIT}>Same as {from} ({UNIT_LABELS[inherited]})</option>
    <option value="metric">Metric</option>
    <option value="imperial">Imperial</option>
  </select>
{/snippet}

<h3>Units</h3>
<FeedbackLine {feedback} />
<div class="fields">
  <label>General units
    <select value={$unitPrefs.general} onchange={(e) => feedback.run(() => setUnits((e.target as HTMLSelectElement).value as Units), "Saved.")}>
      <option value="metric">Metric</option>
      <option value="imperial">Imperial</option>
    </select>
  </label>
</div>
<p class="muted">
  The general units apply to body weight and height, and to every sport not set otherwise below. A sub-sport can differ
  from its sport, for example imperial for treadmill runs only.
</p>
<table>
  <thead><tr><th>Sport</th><th>Units</th></tr></thead>
  <tbody>
    {#each SPORTS as sport (sport)}
      <tr>
        <td>{SPORT_LABELS[sport]}</td>
        <td>{@render unitsSelect(SPORT_LABELS[sport], "general", $unitPrefs.general, overrideFor($unitPrefs.overrides, sport, null), (v) => save(sport, null, v))}</td>
      </tr>
      {#each subOverrides(sport) as o (o.sub_sport)}
        <tr>
          <td class="sub">↳ {subSportLabel(o.sub_sport!)}</td>
          <td>{@render unitsSelect(`${SPORT_LABELS[sport]} · ${subSportLabel(o.sub_sport!)}`, SPORT_LABELS[sport], $sportUnits(sport), o.units, (v) => save(sport, o.sub_sport, v))}</td>
        </tr>
      {/each}
    {/each}
  </tbody>
</table>
<div class="row add">
  <span>Set a sub-sport</span>
  <select aria-label="Sport of the sub-sport" bind:value={newSport}>
    {#each SPORTS as s (s)}<option value={s}>{SPORT_LABELS[s]}</option>{/each}
  </select>
  <input aria-label="Sub-sport" list="unit-sub-sports" placeholder="e.g. treadmill" bind:value={newSub} onkeydown={(e) => e.key === "Enter" && addSubSport()} />
  <datalist id="unit-sub-sports">
    {#each SUB_SPORTS[newSport] as s (s)}<option value={s}>{subSportLabel(s)}</option>{/each}
  </datalist>
  <select aria-label="Units of the sub-sport" bind:value={newUnits}>
    <option value="metric">Metric</option>
    <option value="imperial">Imperial</option>
  </select>
  <button onclick={addSubSport} disabled={!subSportKey(newSub)}>Add</button>
</div>

<style>
  .sub {
    padding-left: 1.5em;
  }
  .add {
    gap: 6px;
    align-items: center;
    margin-top: 8px;
    flex-wrap: wrap;
  }
</style>
