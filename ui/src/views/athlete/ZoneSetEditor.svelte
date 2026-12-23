<script lang="ts">
  // Edits one zone set. Each zone starts at a rule (a percentage of a
  // threshold, of heart rate reserve or of CP30), which moves with the
  // thresholds it names, or at a fixed value. Values show and can be typed
  // in bpm, W or pace, using the thresholds in effect on the set's date;
  // typing a value into a rule keeps the rule and changes its percentage.
  import { untrack } from "svelte";
  import type { Sport, Threshold, ZoneBound, ZoneKind, ZoneRef, ZoneSet } from "../../api/client";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS } from "../../lib/format";
  import { THRESHOLD_KINDS } from "../../lib/thresholds";
  import {
    ZONE_REFS,
    boundValue,
    isFixed,
    kindUnit,
    neededThresholds,
    parseValue,
    percentFor,
    refLabel,
    valueText,
  } from "../../lib/zone-rules";
  import type { Where } from "../../lib/zone-rules";
  import { scopePaceUnit, speedOverrides } from "../../lib/pace";
  import { sportUnits } from "../../state/context";

  let {
    zoneSet,
    thresholds,
    onsave,
    oncancel,
  }: { zoneSet: ZoneSet; thresholds: Threshold[]; onsave: (z: ZoneSet, asNew: boolean) => void; oncancel: () => void } = $props();

  const KINDS: { kind: ZoneKind; label: string }[] = [
    { kind: "power", label: "Power" },
    { kind: "pace", label: "Pace" },
    { kind: "hr", label: "Heart rate" },
  ];
  const FIXED = "fixed";

  // A copy to edit; the caller re-creates the editor for another set.
  let editing = $state<ZoneSet>(untrack(() => $state.snapshot(zoneSet)));
  let error = $state<string | null>(null);

  const where = $derived<Where>({ thresholds, sport: editing.sport, sub: editing.sub_sport, date: editing.valid_from });
  const values = $derived(editing.bounds.map((b) => boundValue(b, where)));
  const units = $derived($sportUnits(editing.sport, editing.sub_sport));
  const pace = $derived.by(() => {
    void $speedOverrides;
    return scopePaceUnit(editing.sport, editing.sub_sport, units);
  });
  const unit = $derived(kindUnit(editing.kind, units, pace));
  const rising = $derived(values.every((v, i) => i === 0 || v === null || values[i - 1] === null || v > values[i - 1]!));
  const missing = $derived(neededThresholds(editing.bounds).filter((k) => !boundValue({ percent: 100, of: k }, where)));

  const thresholdLabel = (k: string) => THRESHOLD_KINDS.find((t) => t.kind === k)?.label ?? k;

  function setKind(kind: ZoneKind) {
    editing.kind = kind;
    // Rules naming another kind's thresholds take this kind's first.
    editing.bounds = editing.bounds.map((b) => (isFixed(b) || ZONE_REFS[kind].includes(b.of) ? b : { percent: b.percent, of: ZONE_REFS[kind][0] }));
  }

  /** Changes a zone's rule, keeping its value where both sides can show it. */
  function setRule(i: number, rule: string) {
    const value = values[i];
    if (rule === FIXED) {
      editing.bounds[i] = { value: value ?? 0 };
      return;
    }
    const of = rule as ZoneRef;
    const old = editing.bounds[i];
    const kept = value === null ? null : percentFor(of, value, where);
    editing.bounds[i] = { percent: kept ?? (isFixed(old) ? 100 : old.percent), of };
  }

  /** Takes a value typed in the kind's unit; blank is the open bottom. */
  function setValue(i: number, text: string) {
    const b = editing.bounds[i];
    const value = text.trim() ? parseValue(editing.kind, text, units, pace) : 0;
    const percent = value === null || isFixed(b) ? null : percentFor(b.of, value, where);
    if (value === null || (!isFixed(b) && percent === null)) {
      error = `Enter the value in ${unit}.`;
      return;
    }
    error = null;
    editing.bounds[i] = isFixed(b) ? { value } : { percent: percent!, of: b.of };
  }

  /** Replaces the rules with their values, to adjust by hand. */
  function fixValues() {
    editing.bounds = editing.bounds.map((b, i): ZoneBound => (values[i] === null ? b : { value: values[i]! }));
  }

  function addZone() {
    const last = editing.bounds[editing.bounds.length - 1];
    const next: ZoneBound = !last ? { value: 0 } : isFixed(last) ? { value: last.value * 1.1 } : { percent: last.percent + 10, of: last.of };
    editing.bounds = [...editing.bounds, next];
    editing.names = [...editing.names, `Z${editing.names.length + 1}`];
  }

  function dropZone(i: number) {
    editing.bounds = editing.bounds.filter((_, j) => j !== i);
    editing.names = editing.names.filter((_, j) => j !== i);
  }
</script>

<div class="modal-backdrop" use:escapeClose={oncancel}>
  <div class="modal form">
    <h3>{editing.id ? "Edit zone set" : "New zone set"}</h3>
    {#if error}<p class="error">{error}</p>{/if}
    <label>Sport
      <select bind:value={editing.sport}>
        <option value={null}>All sports</option>
        {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
      </select>
    </label>
    <label>Sub-sport <input value={editing.sub_sport ?? ""} oninput={(e) => (editing.sub_sport = (e.target as HTMLInputElement).value || null)} /></label>
    <label>Kind
      <select value={editing.kind} onchange={(e) => setKind((e.target as HTMLSelectElement).value as ZoneKind)}>
        {#each KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}
      </select>
    </label>
    <label>Valid from <input type="date" bind:value={editing.valid_from} /></label>
    <table>
      <thead><tr><th>Name</th><th>Starts at</th><th class="num">%</th><th class="num">{unit}</th><th></th></tr></thead>
      <tbody>
        {#each editing.bounds as b, i (i)}
          <tr>
            <td><input bind:value={editing.names[i]} /></td>
            <td>
              <select value={isFixed(b) ? FIXED : b.of} onchange={(e) => setRule(i, (e.target as HTMLSelectElement).value)} aria-label="Rule">
                {#each ZONE_REFS[editing.kind] as r (r)}<option value={r}>% of {refLabel(r)}</option>{/each}
                <option value={FIXED}>Fixed value</option>
              </select>
            </td>
            <td class="num">
              {#if !isFixed(b)}<input type="number" step="0.5" class="pct" bind:value={b.percent} aria-label="Percent" />{/if}
            </td>
            <td class="num">
              <input
                class="value"
                value={values[i] === null ? "" : valueText(editing.kind, values[i]!, units, pace)}
                placeholder={editing.kind === "pace" && values[i] === 0 ? "slowest" : "–"}
                disabled={values[i] === null}
                onchange={(e) => setValue(i, (e.target as HTMLInputElement).value)}
                aria-label={`Value in ${unit}`}
              />
            </td>
            <td><button onclick={() => dropZone(i)} title="Remove zone">✕</button></td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if missing.length}
      <p class="muted">
        Add {missing.map(thresholdLabel).join(" and ")} for {editing.sport ? SPORT_LABELS[editing.sport] : "all sports"} from {editing.valid_from}
        or earlier to see the values of the rules that use them.
      </p>
    {/if}
    {#if !rising}<p class="error">Each zone should start above the one before it.</p>{/if}
    {#if editing.kind === "pace"}<p class="muted">A pace zone runs from its pace to the next zone's faster one.</p>{/if}
    <div class="row">
      <button onclick={addZone}>Add zone</button>
      <button onclick={fixValues} title="Replace each rule with its value now, to adjust the values by hand">Use fixed values</button>
      <span class="grow"></span>
      <button onclick={oncancel}>Cancel</button>
      {#if editing.id}<button onclick={() => onsave(editing, true)} title="Keep this set and add the edited one, from its valid-from date">Save as new set</button>{/if}
      <button class="primary" onclick={() => onsave(editing, false)}>Save</button>
    </div>
  </div>
</div>

<style>
  .form label {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px;
    margin-bottom: 6px;
    align-items: center;
  }
  .pct {
    width: 64px;
  }
  .value {
    width: 80px;
  }
</style>
