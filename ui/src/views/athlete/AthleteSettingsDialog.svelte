<script lang="ts">
  // Athlete info (not Settings' Athlete group): the details that rarely
  // change, and which zones each sport uses first. Dated values (body
  // metrics, thresholds, zones) live on the Athlete tab; units are an app
  // setting.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Athlete, Sport, ZoneKind } from "../../api/client";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, fromKg, heightText, parseHeight, toKg } from "../../lib/format";
  import { PLACES, fromRows, newRow, priorityRows } from "../../lib/zone-priority";
  import type { PriorityRow } from "../../lib/zone-priority";
  import { bumpData, units } from "../../state/context";

  const KINDS: { kind: ZoneKind; label: string }[] = [
    { kind: "power", label: "Power" },
    { kind: "pace", label: "Pace" },
    { kind: "hr", label: "Heart rate" },
  ];
  const ORDINALS = ["1st", "2nd", "3rd"];

  let { onclose }: { onclose: () => void } = $props();

  let athlete = $state<Athlete | null>(null);
  let height = $state("");
  let defaultWeight = $state("");
  let priorities = $state<PriorityRow[]>([]);
  let error = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    try {
      const a = await api.athleteGet();
      height = heightText(a.height_cm, $units);
      defaultWeight = a.default_weight_kg ? fromKg(a.default_weight_kg, $units).toFixed(1) : "";
      priorities = priorityRows(a.zone_priorities);
      athlete = a;
    } catch (e) {
      error = errorMessage(e);
    }
  });

  /** A typed number, `null` when blank, `undefined` when unreadable. */
  function optional(text: string, read: (t: string) => number | null): number | null | undefined {
    if (!text.trim()) return null;
    return read(text) ?? undefined;
  }

  async function save() {
    if (!athlete) return;
    const height_cm = optional(height, (t) => parseHeight(t, $units));
    const default_weight_kg = optional(defaultWeight, (t) => {
      const v = Number(t.replace(",", "."));
      return Number.isFinite(v) && v > 0 ? toKg(v, $units) : null;
    });
    if (height_cm === undefined) {
      error = $units === "imperial" ? "Enter the height as 5'11\" or in inches." : "Enter the height in cm.";
      return;
    }
    if (default_weight_kg === undefined) {
      error = "Enter the default weight as a number.";
      return;
    }
    const zone_priorities = fromRows(priorities);
    if (typeof zone_priorities === "string") {
      error = zone_priorities;
      return;
    }
    try {
      await api.athleteUpdate({ ...athlete, height_cm, default_weight_kg, zone_priorities });
      bumpData();
      onclose();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.target as Element).matches("input")) {
      e.preventDefault();
      save();
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="modal-backdrop" use:escapeClose={onclose} onkeydown={keydown}>
  <div class="modal" role="dialog" aria-modal="true" aria-label="Athlete info">
    <h3>Athlete info</h3>
    {#if error}<p class="error">{error}</p>{/if}
    {#if athlete}
      <div class="fields">
        <label>Name <input bind:value={athlete.name} /></label>
        <label>Sex
          <select bind:value={athlete.sex} title="Selects the TRIMP constants">
            <option value={null}>–</option>
            <option value="female">Female</option>
            <option value="male">Male</option>
          </select>
        </label>
        <label>Birth year <input type="number" bind:value={athlete.birth_year} /></label>
        <label>Height ({$units === "imperial" ? "ft and in" : "cm"}) <input bind:value={height} placeholder={$units === "imperial" ? `5'11"` : "180"} /></label>
        <label title="Used before the first weight entry, for W/kg and other per-kg metrics">
          Default weight ({$units === "imperial" ? "lb" : "kg"}) <input bind:value={defaultWeight} inputmode="decimal" />
        </label>
      </div>

      <h4>Zone priority</h4>
      <p class="muted">
        Time in zones and training load use the first of these an activity has data and zones for (for load: power TSS, pace
        rTSS or hrTSS). A sport's row beats the all-sports one, and a sub-sport's beats its sport's.
      </p>
      <table>
        <thead>
          <tr><th>Sport</th><th>Sub-sport</th>{#each ORDINALS as o (o)}<th>{o}</th>{/each}<th></th></tr>
        </thead>
        <tbody>
          {#each priorities as row, i (i)}
            <tr>
              <td>
                {#if row.sport === null}All sports{:else}
                  <select bind:value={row.sport} aria-label="Sport">
                    {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
                  </select>
                {/if}
              </td>
              <td>{#if row.sport !== null}<input class="sub" value={row.sub_sport ?? ""} oninput={(e) => (row.sub_sport = (e.target as HTMLInputElement).value || null)} placeholder="any" />{/if}</td>
              {#each Array.from({ length: PLACES }, (_, p) => p) as p (p)}
                <td>
                  <select bind:value={row.kinds[p]} aria-label={`${ORDINALS[p]} choice`}>
                    <option value="">–</option>
                    {#each KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}
                  </select>
                </td>
              {/each}
              <td>{#if row.sport !== null}<button onclick={() => priorities.splice(i, 1)} title="Remove">✕</button>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      <button onclick={() => priorities.push(newRow("run"))}>Add sport</button>
    {/if}
    <div class="row actions">
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" onclick={save} disabled={!athlete}>Save</button>
    </div>
  </div>
</div>

<style>
  .modal {
    width: min(640px, 90vw);
  }
  h4 {
    margin: 14px 0 0;
  }
  .sub {
    width: 8em;
  }
  .fields {
    display: grid;
    gap: 6px;
  }
  .fields label {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 8px;
    align-items: center;
  }
  .actions {
    margin-top: 12px;
  }
</style>
