<script lang="ts">
  // Units: the general system, and overrides for sports and sub-sports,
  // such as metric everywhere but pounds for strength training. Then how
  // each sport reads speed: as speed, or as pace per a distance, for the
  // user's own sports too.
  import type { Sport } from "../../api/client";
  import { setSpeedOverride, setUnitOverride, setUnits } from "../../lib/display";
  import { SPORT_LABELS, SUB_SPORTS, subSportKey, subSportLabel } from "../../lib/format";
  import type { Units } from "../../lib/format";
  import { PACE_UNITS, SPEED_SHOWS, speedOverrides, speedShow } from "../../lib/pace";
  import type { SpeedShow } from "../../lib/pace";
  import { sportDef, sports, subSportsOf } from "../../lib/sports.svelte";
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

  /** Every sport not hidden, built-in ones first, then the user's own. */
  const speedSports = $derived(sports.all.filter((d) => !d.hidden));
  const SHOW_LABELS: Record<SpeedShow, (u: Units) => string> = {
    speed: (u) => `Speed (${u === "imperial" ? "mph" : "km/h"})`,
    km: () => "Pace per km",
    mi: () => "Pace per mile",
    "500m": () => "Pace per 500 m",
    "100m": () => "Pace per 100 m",
    "100yd": () => "Pace per 100 yd",
  };
  const showLabel = (show: SpeedShow, u: Units) => (show === "speed" ? SHOW_LABELS.speed(u) : `${SHOW_LABELS[show](u)} (${PACE_UNITS[show].label})`);
  const subSpeedOverrides = (key: string) => $speedOverrides.filter((o) => o.sport === key && o.sub_sport !== null);
  const speedSetting = (key: string, sub: string | null) => $speedOverrides.find((o) => o.sport === key && o.sub_sport === sub)?.show;
  /** How a sport, or one of its sub-sports, reads without its own setting. */
  function inheritedShow(key: string, sub: string | null): SpeedShow {
    const base = sportDef(key)?.base ?? (key as Sport);
    const rest = $speedOverrides.filter((o) => !(o.sport === key && o.sub_sport === sub));
    const of = { sport: base, sub_sport: sub, custom_sport: key === base ? null : key };
    return speedShow(of, $sportUnits(base, sub), rest);
  }
  function saveSpeed(key: string, sub: string | null, value: string) {
    void feedback.run(() => setSpeedOverride(key, sub, value === INHERIT ? null : (value as SpeedShow)), "Saved.");
  }

  let newSpeedSport = $state("swim");
  let newSpeedSub = $state("");
  let newSpeedShow = $state<SpeedShow>("100m");
  function addSpeedSubSport() {
    const sub = subSportKey(newSpeedSub);
    if (!sub) return;
    saveSpeed(newSpeedSport, sub, newSpeedShow);
    newSpeedSub = "";
  }
</script>

{#snippet speedSelect(label: string, key: string, sub: string | null)}
  {@const u = $sportUnits(sportDef(key)?.base ?? (key as Sport), sub)}
  <select aria-label={`Speed for ${label}`} value={speedSetting(key, sub) ?? INHERIT} onchange={(e) => saveSpeed(key, sub, (e.target as HTMLSelectElement).value)}>
    <option value={INHERIT}>Default: {showLabel(inheritedShow(key, sub), u)}</option>
    {#each SPEED_SHOWS as s (s)}<option value={s}>{showLabel(s, u)}</option>{/each}
  </select>
{/snippet}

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

<h3>Speed and pace</h3>
<p class="muted">
  How each sport shows speed: as speed, or as pace, the time per distance. By default runs, walks and hikes show pace per
  km or mile, swims per 100 m or 100 yd, rows per 500 m, and other sports speed. Your own sports follow the sport they
  count as unless set here.
</p>
<table>
  <thead><tr><th>Sport</th><th>Shown as</th></tr></thead>
  <tbody>
    {#each speedSports as d (d.key)}
      <tr>
        <td>{d.label}{d.builtin ? "" : ` (${SPORT_LABELS[d.base]})`}</td>
        <td>{@render speedSelect(d.label, d.key, null)}</td>
      </tr>
      {#each subSpeedOverrides(d.key) as o (o.sub_sport)}
        <tr>
          <td class="sub">↳ {subSportLabel(o.sub_sport!)}</td>
          <td>{@render speedSelect(`${d.label} · ${subSportLabel(o.sub_sport!)}`, d.key, o.sub_sport)}</td>
        </tr>
      {/each}
    {/each}
  </tbody>
</table>
<div class="row add">
  <span>Set a sub-sport</span>
  <select aria-label="Sport of the sub-sport" bind:value={newSpeedSport}>
    {#each speedSports as d (d.key)}<option value={d.key}>{d.label}</option>{/each}
  </select>
  <input aria-label="Sub-sport" list="speed-sub-sports" placeholder="e.g. open_water" bind:value={newSpeedSub} onkeydown={(e) => e.key === "Enter" && addSpeedSubSport()} />
  <datalist id="speed-sub-sports">
    {#each subSportsOf(newSpeedSport) as s (s)}<option value={s}>{subSportLabel(s)}</option>{/each}
  </datalist>
  <select aria-label="How the sub-sport shows speed" bind:value={newSpeedShow}>
    {#each SPEED_SHOWS as s (s)}<option value={s}>{showLabel(s, $unitPrefs.general)}</option>{/each}
  </select>
  <button onclick={addSpeedSubSport} disabled={!subSportKey(newSpeedSub)}>Add</button>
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
