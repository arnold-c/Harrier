<script lang="ts">
  // Saves thresholds measured on an activity, together: the same date and
  // source keep an AeT test's heart rate linked to the power and pace at
  // it. They can apply to every sport, the activity's sport, or its
  // sub-sport, and each value can be left out or corrected first.
  import { untrack } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { Sport } from "../../api/client";
  import { notify } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS } from "../../lib/format";
  import { THRESHOLD_KINDS, fromInput, inputUnit, toInput } from "../../lib/thresholds";
  import type { ThresholdProposal } from "../../lib/thresholds";
  import { scopePaceUnit } from "../../lib/pace";
  import { bumpData, sportUnits } from "../../state/context";

  let { proposal, onclose }: { proposal: ThresholdProposal; onclose: () => void } = $props();

  type Scope = "all" | "sport" | "sub";
  const p = untrack(() => proposal);
  /** Values are typed in the activity's units and pace unit, whatever scope they are saved for. */
  const units = $sportUnits(p.sport, p.sub_sport);
  const pace = scopePaceUnit(p.sport, p.sub_sport, units);
  let scope = $state<Scope>("sport");
  let date = $state(p.date);
  let rows = $state(p.values.map((v) => ({ kind: v.kind, text: toInput(v.kind, v.value, units, pace), on: true })));
  let error = $state<string | null>(null);

  const label = (k: string) => THRESHOLD_KINDS.find((t) => t.kind === k)?.label ?? k;

  async function save() {
    const sport: Sport | null = scope === "all" ? null : p.sport;
    const sub = scope === "sub" ? p.sub_sport : null;
    const chosen = rows.filter((r) => r.on).map((r) => ({ kind: r.kind, value: fromInput(r.kind, r.text, units, pace) }));
    const bad = chosen.find((r) => r.value === null);
    if (bad) {
      error = `Enter ${label(bad.kind)} in ${inputUnit(bad.kind, units, pace)}.`;
      return;
    }
    try {
      for (const r of chosen) {
        await api.thresholdsUpsert({ id: null, sport, sub_sport: sub, kind: r.kind, value: r.value!, valid_from: date, source: p.source });
      }
      bumpData();
      notify(`Saved ${chosen.map((r) => label(r.kind)).join(", ")} from ${date}.`);
      onclose();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal" role="dialog" aria-modal="true" aria-label={p.title}>
    <h3>{p.title}</h3>
    <p class="muted">{p.detail}</p>
    {#if error}<p class="error">{error}</p>{/if}
    <table>
      <tbody>
        {#each rows as r (r.kind)}
          <tr>
            <td><label><input type="checkbox" bind:checked={r.on} /> {label(r.kind)}</label></td>
            <td><input class="value" bind:value={r.text} disabled={!r.on} /> {inputUnit(r.kind, units, pace)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    <div class="fields">
      <span>Applies to</span>
      <div class="choices">
        <label><input type="radio" bind:group={scope} value="all" /> All sports</label>
        <label><input type="radio" bind:group={scope} value="sport" /> {SPORT_LABELS[p.sport]}</label>
        {#if p.sub_sport}<label><input type="radio" bind:group={scope} value="sub" /> {SPORT_LABELS[p.sport]} · {p.sub_sport}</label>{/if}
      </div>
      <span>Valid from</span>
      <input type="date" bind:value={date} />
    </div>
    <div class="row actions">
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" onclick={save} disabled={!rows.some((r) => r.on)}>Save thresholds</button>
    </div>
  </div>
</div>

<style>
  .modal {
    width: min(520px, 90vw);
  }
  .value {
    width: 80px;
  }
  .fields {
    display: grid;
    grid-template-columns: 100px 1fr;
    gap: 8px;
    align-items: center;
    margin-top: 10px;
  }
  .choices {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
  }
  .actions {
    margin-top: 12px;
  }
</style>
