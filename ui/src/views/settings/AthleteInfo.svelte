<script lang="ts">
  // The athlete's details that rarely change: name, sex, birth year,
  // height and the weight used before the first weigh-in. Dated values
  // (body metrics, thresholds, zones) live on the Athlete tab; which zones
  // each sport uses first is in Zones (ZonePriorities). Each field saves
  // when it is left.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { Athlete } from "../../api/client";
  import { saveAthlete } from "../../app/athlete";
  import { fromKg, heightText, parseHeight, toKg } from "../../lib/format";
  import { units } from "../../state/context";
  import { refreshAthletes } from "../../state/athletes";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let athlete = $state<Athlete | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    await feedback.run(async () => {
      athlete = await api.athleteGet();
    });
  });

  function save(change: Partial<Athlete>, after?: () => Promise<void>) {
    feedback.run(async () => {
      athlete = await saveAthlete(change);
      await after?.();
    }, "Saved.");
  }

  function value(e: Event): string {
    return (e.target as HTMLInputElement | HTMLSelectElement).value.trim();
  }

  function saveName(e: Event) {
    const name = value(e);
    if (!name) feedback.error = "The athlete needs a name.";
    else if (name !== athlete?.name) save({ name }, refreshAthletes);
  }

  function saveBirthYear(e: Event) {
    const text = value(e);
    const year = Number(text);
    if (text && !Number.isInteger(year)) feedback.error = "Enter the birth year as a year.";
    else save({ birth_year: text ? year : null });
  }

  function saveHeight(e: Event) {
    const text = value(e);
    const height_cm = text ? parseHeight(text, $units) : null;
    if (text && height_cm === null) feedback.error = $units === "imperial" ? "Enter the height as 5'11\" or in inches." : "Enter the height in cm.";
    else save({ height_cm });
  }

  function saveWeight(e: Event) {
    const text = value(e);
    const v = Number(text.replace(",", "."));
    if (text && !(Number.isFinite(v) && v > 0)) feedback.error = "Enter the default weight as a number.";
    else save({ default_weight_kg: text ? toKg(v, $units) : null });
  }
</script>

<h3>Athlete info</h3>
<FeedbackLine {feedback} />
{#if athlete}
  <div class="fields">
    <label>Name <input value={athlete.name} onchange={saveName} /></label>
    <label title="Selects the TRIMP constants">
      Sex
      <select value={athlete.sex ?? ""} onchange={(e) => save({ sex: (value(e) || null) as Athlete["sex"] })}>
        <option value="">–</option>
        <option value="female">Female</option>
        <option value="male">Male</option>
      </select>
    </label>
    <label>Birth year <input type="number" value={athlete.birth_year ?? ""} onchange={saveBirthYear} /></label>
    <label>
      Height ({$units === "imperial" ? "ft and in" : "cm"})
      <input value={heightText(athlete.height_cm, $units)} placeholder={$units === "imperial" ? `5'11"` : "180"} onchange={saveHeight} />
    </label>
    <label title="Used before the first weight entry, for W/kg and other per-kg metrics">
      Default weight ({$units === "imperial" ? "lb" : "kg"})
      <input
        value={athlete.default_weight_kg ? fromKg(athlete.default_weight_kg, $units).toFixed(1) : ""}
        inputmode="decimal"
        onchange={saveWeight}
      />
    </label>
  </div>
{/if}
