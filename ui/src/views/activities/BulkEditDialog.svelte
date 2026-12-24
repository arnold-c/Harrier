<script lang="ts">
  // Edits the activities picked in the list at once: sport and sub-sport,
  // an item of equipment (for those of its sport), workout code and zone, RPE,
  // weight and keywords. Only the fields ticked
  // change; each activity keeps the rest.
  import { onMount, untrack } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { Activity } from "../../api/client";
  import { bulkPatch, parseKeywords } from "../../lib/bulk-edit";
  import type { BulkEdit, KeywordMode } from "../../lib/bulk-edit";
  import { escapeClose } from "../../lib/escape";
  import { WORKOUT_ZONES, subSportKey, subSportLabel, toKg } from "../../lib/format";
  import { notify } from "../../lib/ask";
  import { activitySportKey, pickableSports, sports, subSportsOf } from "../../lib/sports.svelte";
  import { BIKE_CATEGORY, bikeFirst, categoryLabel } from "../../lib/equipment";
  import { equipment } from "../../lib/equipment.svelte";
  import { bumpData, units } from "../../state/context";

  let { activities, onclose }: { activities: Activity[]; onclose: () => void } = $props();

  // Which fields change, and to what.
  let on = $state({ sport: false, sub: false, gear: false, code: false, zone: false, rpe: false, weight: false, keywords: false });
  /** The equipment of the picked activities' sports, and its categories. */
  const gear = $derived(equipment.all.filter((e) => activities.some((a) => a.sport === e.sport)));
  const categories = $derived([...new Set(gear.map((e) => e.category))].sort(bikeFirst));
  let category = $state(BIKE_CATEGORY);
  let item = $state("");
  $effect(() => {
    if (categories.length && !categories.includes(category)) category = categories[0];
  });
  const items = $derived(gear.filter((e) => e.category === category));
  /** The picked activities the item (or clearing the category) applies to: those of its sport. */
  const fitted = $derived.by(() => {
    const chosen = items.find((e) => String(e.id) === item);
    const sports = new Set(chosen ? [chosen.sport] : items.map((e) => e.sport));
    return activities.filter((a) => sports.has(a.sport));
  });
  /** The sport all the activities share, if they do. */
  const shared = $derived.by(() => {
    const keys = [...new Set(activities.map(activitySportKey))];
    return keys.length === 1 ? keys[0] : null;
  });
  let sport = $state(untrack(() => shared ?? "bike"));
  let sub = $state("");
  let otherSub = $state("");
  let code = $state("");
  let zone = $state("");
  let rpe = $state("");
  let weightText = $state("");
  let keywordMode = $state<KeywordMode>("add");
  let keywordText = $state("");
  let codes = $state<string[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);

  /** Sub-sports to offer: the new sport's, else those of the activities' sports. */
  const subOptions = $derived.by(() => {
    const keys = on.sport ? [sport] : shared ? [shared] : [...new Set(activities.map(activitySportKey))];
    return [...new Set(keys.flatMap(subSportsOf))];
  });
  const OTHER = "*other";

  onMount(() => {
    api.workoutCodes().then((c) => (codes = c)).catch(() => {});
  });

  const number = (text: string): number | null => {
    const n = Number(text);
    return text.trim() !== "" && Number.isFinite(n) ? n : null;
  };

  /** The edit the ticked fields make; blank fields clear theirs. */
  function edit(): BulkEdit {
    const e: BulkEdit = {};
    if (on.sport) e.sport = sport;
    if (on.sub) e.sub_sport = sub === OTHER ? subSportKey(otherSub) || null : sub || null;
    if (on.code) e.workout_code = code.trim() || null;
    if (on.zone) e.workout_zone = zone ? Number(zone) : null;
    if (on.rpe) e.rpe = number(rpe);
    if (on.weight) {
      const w = number(weightText);
      e.weight_kg = w === null ? null : toKg(w, $units);
    }
    if (on.keywords) e.keywords = { mode: keywordMode, words: parseKeywords(keywordText) };
    return e;
  }

  const invalid = $derived.by(() => {
    if (on.rpe && rpe.trim() !== "" && !(number(rpe)! >= 1 && number(rpe)! <= 10)) return "RPE runs from 1 to 10.";
    if (on.weight && weightText.trim() !== "" && !(number(weightText)! > 0)) return "A weight must be above zero.";
    if (on.keywords && keywordMode !== "replace" && parseKeywords(keywordText).length === 0) return "Type the keywords, with commas between them.";
    return null;
  });
  const anything = $derived(Object.values(on).some(Boolean));

  async function apply() {
    const e = edit();
    busy = true;
    error = null;
    const touched = new Set<number>();
    const failed: string[] = [];
    if (on.gear && fitted.length > 0) {
      try {
        await api.setActivityEquipment(fitted.map((a) => a.id), category, item ? Number(item) : null);
        for (const a of fitted) touched.add(a.id);
      } catch (err) {
        failed.push(`${categoryLabel(category)}: ${errorMessage(err)}`);
      }
    }
    for (const a of activities) {
      const patch = bulkPatch(a, e, sports.all);
      if (!patch) continue;
      try {
        await api.updateActivity(a.id, patch);
        touched.add(a.id);
      } catch (err) {
        failed.push(`${a.name}: ${errorMessage(err)}`);
      }
    }
    busy = false;
    const changed = touched.size;
    if (changed > 0) bumpData();
    if (failed.length > 0) {
      error = `${failed.length} could not be changed. ${failed.join("; ")}`;
      return;
    }
    notify(changed === 0 ? "Nothing to change." : `Changed ${changed} ${changed === 1 ? "activity" : "activities"}.`);
    onclose();
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal bulk" role="dialog" aria-modal="true" aria-label="Edit activities">
    <h3>Edit {activities.length} {activities.length === 1 ? "activity" : "activities"}</h3>
    <p class="muted">Tick what to change; the rest stays as each activity has it. A blank value clears the field.</p>
    <div class="grid">
      <label class="tick"><input type="checkbox" bind:checked={on.sport} /> Sport</label>
      <select bind:value={sport} disabled={!on.sport} aria-label="Sport">
        {#each pickableSports(shared) as d (d.key)}<option value={d.key}>{d.label}</option>{/each}
      </select>

      <label class="tick"><input type="checkbox" bind:checked={on.sub} /> Sub-sport</label>
      <span class="row">
        <select bind:value={sub} disabled={!on.sub} aria-label="Sub-sport">
          <option value="">None</option>
          {#each subOptions as s (s)}<option value={s}>{subSportLabel(s)}</option>{/each}
          <option value={OTHER}>Other…</option>
        </select>
        {#if on.sub && sub === OTHER}
          <input aria-label="Other sub-sport" placeholder="e.g. commuting" bind:value={otherSub} />
        {/if}
      </span>

      <label class="tick" title="For the activities of the item's sport among them"><input type="checkbox" bind:checked={on.gear} disabled={categories.length === 0} /> Equipment</label>
      <span class="row">
        <select bind:value={category} disabled={!on.gear} aria-label="Equipment category" onchange={() => (item = "")}>
          {#each categories as c (c)}<option value={c}>{categoryLabel(c)}</option>{/each}
        </select>
        <select bind:value={item} disabled={!on.gear} aria-label="Item">
          <option value="">None</option>
          {#each items as e (e.id)}<option value={String(e.id)}>{e.name}</option>{/each}
        </select>
        {#if on.gear && fitted.length < activities.length}
          <span class="muted">for {fitted.length} of them</span>
        {/if}
      </span>

      <label class="tick"><input type="checkbox" bind:checked={on.code} /> Workout code</label>
      <input list="bulk-codes" bind:value={code} disabled={!on.code} placeholder="e.g. 5x10min Z4" aria-label="Workout code" />

      <label class="tick"><input type="checkbox" bind:checked={on.zone} /> Workout zone</label>
      <select bind:value={zone} disabled={!on.zone} aria-label="Workout zone">
        <option value="">None</option>
        {#each WORKOUT_ZONES as z (z.zone)}<option value={String(z.zone)}>{z.label}</option>{/each}
      </select>

      <label class="tick"><input type="checkbox" bind:checked={on.rpe} /> RPE</label>
      <input type="number" min="1" max="10" step="0.5" bind:value={rpe} disabled={!on.rpe} placeholder="1–10" aria-label="RPE" />

      <label class="tick"><input type="checkbox" bind:checked={on.weight} /> Weight</label>
      <span class="row">
        <input type="number" min="0" step="0.1" bind:value={weightText} disabled={!on.weight} placeholder="from weight entries" aria-label="Weight" />
        <span class="muted">{$units === "imperial" ? "lb" : "kg"}</span>
      </span>

      <label class="tick"><input type="checkbox" bind:checked={on.keywords} /> Keywords</label>
      <span class="row">
        <select bind:value={keywordMode} disabled={!on.keywords} aria-label="How to change the keywords">
          <option value="add">Add</option>
          <option value="remove">Remove</option>
          <option value="replace">Replace with</option>
        </select>
        <input class="grow" bind:value={keywordText} disabled={!on.keywords} placeholder="hills, race" aria-label="Keywords" />
      </span>
    </div>
    <datalist id="bulk-codes">
      {#each codes as c (c)}<option value={c}></option>{/each}
    </datalist>
    {#if invalid && anything}<p class="error">{invalid}</p>{/if}
    {#if error}<p class="error">{error}</p>{/if}
    <div class="row actions">
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" disabled={busy || !anything || !!invalid} onclick={apply}>{busy ? "Changing…" : "Change"}</button>
    </div>
  </div>
</div>

<style>
  .bulk h3 {
    margin: 0 0 4px;
  }
  .grid {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px;
    align-items: center;
    margin: 10px 0;
  }
  .tick {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .grid .row {
    gap: 6px;
    align-items: center;
  }
  .actions {
    gap: 6px;
  }
</style>
