<script lang="ts">
  // Dated zone sets: start from a template, edit names and bounds, save.
  // Bounds are stored in percent of the anchor threshold, and can also be
  // typed in its units (W, bpm, or pace per km or mile) using the threshold
  // in effect on the set's date.
  import { api, errorMessage } from "../../api/client";
  import type { Sport, Threshold, ThresholdKind, ZoneKind, ZoneSet, ZoneTemplate } from "../../api/client";
  import { athleteFocus } from "../../app/athlete";
  import { askConfirm } from "../../lib/ask";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import { THRESHOLD_KINDS, boundFromInput, boundToInput, inputUnit, thresholdInEffect } from "../../lib/thresholds";
  import { bumpData, dataVersion, units } from "../../state/context";

  let sets = $state<ZoneSet[]>([]);
  let templates = $state<ZoneTemplate[]>([]);
  let thresholds = $state<Threshold[]>([]);
  let editing = $state<ZoneSet | null>(null);
  let loaded = $state(false);
  let error = $state<string | null>(null);

  $effect(() => {
    void $dataVersion;
    Promise.all([api.zoneSetsList(), api.zoneTemplates(), api.thresholdsList()])
      .then(([s, z, t]) => {
        sets = s.sort((a, b) => b.valid_from.localeCompare(a.valid_from));
        templates = z;
        thresholds = t;
        loaded = true;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const KINDS: { kind: ZoneKind; label: string; anchors: ThresholdKind[] }[] = [
    { kind: "power", label: "Power", anchors: ["cp", "ftp"] },
    { kind: "pace", label: "Pace", anchors: ["threshold_pace"] },
    { kind: "hr", label: "Heart rate", anchors: ["lthr", "max_hr"] },
  ];
  const kindOf = (k: ZoneKind) => KINDS.find((x) => x.kind === k)!;
  const anchorLabel = (k: ThresholdKind) => THRESHOLD_KINDS.find((x) => x.kind === k)?.label ?? k;

  /** The anchor's value on the edited set's date, to show bounds in its units. */
  const anchorValue = $derived(
    editing ? (thresholdInEffect(thresholds, editing.anchor, editing.sport, editing.sub_sport, editing.valid_from)?.value ?? null) : null,
  );
  const unit = $derived(editing ? inputUnit(editing.anchor, $units) : "");

  // Brought here by Athlete → Edit Zones: edit the latest set of that sport
  // and kind, or start one.
  $effect(() => {
    const f = $athleteFocus;
    if (f?.section !== "zones" || !loaded) return;
    athleteFocus.set(null);
    startEditing(f.sport, f.kind);
  });

  function startEditing(sport: Sport | null, kind: ZoneKind) {
    const latest = sets.find((z) => z.sport === sport && z.sub_sport === null && z.kind === kind);
    if (latest) {
      editing = $state.snapshot(latest);
      return;
    }
    const template = templates.find((t) => t.sport === sport && t.kind === kind);
    if (template) {
      fromTemplate(template.id);
      return;
    }
    const anchor = kindOf(kind).anchors[0];
    editing = { id: null, sport, sub_sport: null, kind, anchor, bounds: [0], names: ["Z1"], valid_from: isoDate(new Date()), source: "manual" };
  }

  async function fromTemplate(id: string) {
    if (!id) return;
    try {
      editing = await api.zoneSetsPropose(id, null, isoDate(new Date()));
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function save(asNew = false) {
    if (!editing) return;
    try {
      await api.zoneSetsUpsert(asNew ? { ...editing, id: null, source: "manual" } : editing);
      editing = null;
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function remove(z: ZoneSet) {
    if (!z.id || !(await askConfirm("Delete this zone set?", { action: "Delete", danger: true }))) return;
    await api.zoneSetsDelete(z.id);
    bumpData();
  }

  function setKind(kind: ZoneKind) {
    if (!editing) return;
    editing.kind = kind;
    if (!kindOf(kind).anchors.includes(editing.anchor)) editing.anchor = kindOf(kind).anchors[0];
  }

  /** Sets a bound typed in the anchor's units; blank is the open bottom of zone 1. */
  function setAbsolute(i: number, text: string) {
    if (!editing || !anchorValue) return;
    const percent = text.trim() ? boundFromInput(editing.anchor, text, anchorValue, $units) : 0;
    if (percent === null) {
      error = `Enter the bound in ${unit}.`;
      return;
    }
    error = null;
    editing.bounds[i] = percent;
  }

  function addZone() {
    if (!editing) return;
    const last = editing.bounds[editing.bounds.length - 1] ?? 0;
    editing.bounds = [...editing.bounds, last + 10];
    editing.names = [...editing.names, `Z${editing.names.length + 1}`];
  }

  function dropZone(i: number) {
    if (!editing) return;
    editing.bounds = editing.bounds.filter((_, j) => j !== i);
    editing.names = editing.names.filter((_, j) => j !== i);
  }
</script>

<section>
  <div class="row">
    <h3 class="grow">Zones</h3>
    <select onchange={(e) => fromTemplate((e.target as HTMLSelectElement).value)}>
      <option value="">New from template…</option>
      {#each templates as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
    </select>
  </div>
  {#if error && !editing}<p class="error">{error}</p>{/if}
  <table>
    <thead><tr><th>From</th><th>Sport</th><th>Kind</th><th>Zones (% of anchor)</th><th></th></tr></thead>
    <tbody>
      {#each sets as z (z.id)}
        <tr>
          <td>{z.valid_from}</td>
          <td>{z.sport ? SPORT_LABELS[z.sport] : "All"}{z.sub_sport ? ` · ${z.sub_sport}` : ""}</td>
          <td>{kindOf(z.kind).label} / {anchorLabel(z.anchor)}</td>
          <td class="muted">{z.names.map((n, i) => `${n} ≥${z.bounds[i]}`).join(", ")}</td>
          <td><button onclick={() => (editing = $state.snapshot(z))}>Edit</button> <button class="danger" onclick={() => remove(z)}>✕</button></td>
        </tr>
      {:else}
        <tr><td colspan="5" class="muted">No zone sets yet.</td></tr>
      {/each}
    </tbody>
  </table>
</section>

{#if editing}
  <div class="modal-backdrop">
    <div class="modal form">
      <h3>{editing.id ? "Edit zone set" : "New zone set"}</h3>
      {#if error}<p class="error">{error}</p>{/if}
      <label>Sport
        <select bind:value={editing.sport}>
          <option value={null}>All sports</option>
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
        </select>
      </label>
      <label>Sub-sport <input value={editing.sub_sport ?? ""} oninput={(e) => (editing!.sub_sport = (e.target as HTMLInputElement).value || null)} /></label>
      <label>Kind
        <select value={editing.kind} onchange={(e) => setKind((e.target as HTMLSelectElement).value as ZoneKind)}>
          {#each KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}
        </select>
      </label>
      <label>Anchor
        <select bind:value={editing.anchor}>
          {#each kindOf(editing.kind).anchors as a (a)}<option value={a}>{anchorLabel(a)}</option>{/each}
        </select>
      </label>
      <label>Valid from <input type="date" bind:value={editing.valid_from} /></label>
      <table>
        <thead><tr><th>Name</th><th class="num">From %</th><th class="num">From ({unit})</th><th></th></tr></thead>
        <tbody>
          {#each editing.bounds as bound, i (i)}
            <tr>
              <td><input bind:value={editing.names[i]} /></td>
              <td class="num"><input type="number" class="bound" bind:value={editing.bounds[i]} /></td>
              <td class="num">
                <input
                  class="bound"
                  value={anchorValue ? boundToInput(editing.anchor, bound, anchorValue, $units) : ""}
                  placeholder={editing.kind === "pace" && bound <= 0 ? "slowest" : "–"}
                  disabled={!anchorValue}
                  onchange={(e) => setAbsolute(i, (e.target as HTMLInputElement).value)}
                />
              </td>
              <td><button onclick={() => dropZone(i)}>✕</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if anchorValue}
        <p class="muted">
          {anchorLabel(editing.anchor)} on {editing.valid_from}: {boundToInput(editing.anchor, 100, anchorValue, $units)} {unit}.
          {#if editing.kind === "pace"}A pace zone runs from its pace to the next zone's faster one.{/if}
        </p>
      {:else}
        <p class="muted">
          Add a {anchorLabel(editing.anchor)} threshold for {editing.sport ? SPORT_LABELS[editing.sport] : "all sports"} from
          {editing.valid_from} or earlier to type bounds in {unit}.
        </p>
      {/if}
      <div class="row">
        <button onclick={addZone}>Add zone</button>
        <span class="grow"></span>
        <button onclick={() => (editing = null)}>Cancel</button>
        {#if editing.id}<button onclick={() => save(true)} title="Keep this set and add the edited one, from its valid-from date">Save as new set</button>{/if}
        <button class="primary" onclick={() => save()}>Save</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .form label {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px;
    margin-bottom: 6px;
    align-items: center;
  }
  .bound {
    width: 80px;
  }
</style>
