<script lang="ts">
  // Dated zone sets: start from a template, edit names and bounds, save.
  import { api, errorMessage } from "../../api/client";
  import type { Sport, ThresholdKind, ZoneKind, ZoneSet, ZoneTemplate } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import { bumpData, dataVersion } from "../../state/context";

  let sets = $state<ZoneSet[]>([]);
  let templates = $state<ZoneTemplate[]>([]);
  let editing = $state<ZoneSet | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    void $dataVersion;
    Promise.all([api.zoneSetsList(), api.zoneTemplates()])
      .then(([s, t]) => {
        sets = s.sort((a, b) => b.valid_from.localeCompare(a.valid_from));
        templates = t;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  async function fromTemplate(id: string) {
    if (!id) return;
    try {
      editing = await api.zoneSetsPropose(id, null, isoDate(new Date()));
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function save() {
    if (!editing) return;
    try {
      await api.zoneSetsUpsert(editing);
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

  const KINDS: ZoneKind[] = ["hr", "power", "pace"];
  const ANCHORS: ThresholdKind[] = ["ftp", "cp", "lthr", "max_hr", "threshold_pace"];
</script>

<section>
  <div class="row">
    <h3 class="grow">Zones</h3>
    <select onchange={(e) => fromTemplate((e.target as HTMLSelectElement).value)}>
      <option value="">New from template…</option>
      {#each templates as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
    </select>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <table>
    <thead><tr><th>From</th><th>Sport</th><th>Kind</th><th>Zones (% of anchor)</th><th></th></tr></thead>
    <tbody>
      {#each sets as z (z.id)}
        <tr>
          <td>{z.valid_from}</td>
          <td>{z.sport ? SPORT_LABELS[z.sport] : "All"}{z.sub_sport ? ` · ${z.sub_sport}` : ""}</td>
          <td>{z.kind} / {z.anchor}</td>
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
      <h3>Zone set</h3>
      <label>Sport
        <select bind:value={editing.sport}>
          <option value={null}>All sports</option>
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
        </select>
      </label>
      <label>Sub-sport <input value={editing.sub_sport ?? ""} oninput={(e) => (editing!.sub_sport = (e.target as HTMLInputElement).value || null)} /></label>
      <label>Kind <select bind:value={editing.kind}>{#each KINDS as k (k)}<option value={k}>{k}</option>{/each}</select></label>
      <label>Anchor <select bind:value={editing.anchor}>{#each ANCHORS as a (a)}<option value={a}>{a}</option>{/each}</select></label>
      <label>Valid from <input type="date" bind:value={editing.valid_from} /></label>
      <table>
        <thead><tr><th>Name</th><th class="num">From %</th><th></th></tr></thead>
        <tbody>
          {#each editing.bounds as _b, i (i)}
            <tr>
              <td><input bind:value={editing.names[i]} /></td>
              <td class="num"><input type="number" style="width:70px" bind:value={editing.bounds[i]} /></td>
              <td><button onclick={() => dropZone(i)}>✕</button></td>
            </tr>
          {/each}
        </tbody>
      </table>
      <div class="row"><button onclick={addZone}>Add zone</button><span class="grow"></span><button onclick={() => (editing = null)}>Cancel</button><button class="primary" onclick={save}>Save</button></div>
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
</style>
