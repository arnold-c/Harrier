<script lang="ts">
  // Dated zone sets: start one from a zone system in ZoneTemplatePicker,
  // then edit it in ZoneSetEditor.
  import { api, errorMessage } from "../../api/client";
  import type { Sport, Threshold, ZoneKind, ZoneSet, ZoneTemplate } from "../../api/client";
  import { athleteFocus } from "../../app/athlete";
  import { askConfirm } from "../../lib/ask";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import { boundText } from "../../lib/zone-rules";
  import { bumpData, dataVersion, units } from "../../state/context";
  import ZoneSetEditor from "./ZoneSetEditor.svelte";
  import ZoneTemplatePicker from "./ZoneTemplatePicker.svelte";

  let sets = $state<ZoneSet[]>([]);
  let templates = $state<ZoneTemplate[]>([]);
  let thresholds = $state<Threshold[]>([]);
  let editing = $state<ZoneSet | null>(null);
  /** The picker's starting kind and sport while it is open. */
  let picking = $state<{ kind: ZoneKind; sport: Sport | null } | null>(null);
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

  const KIND_LABELS: Record<ZoneKind, string> = { power: "Power", pace: "Pace", hr: "Heart rate" };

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
    picking = { kind, sport };
  }

  /** Opens a template's zones in the editor, for `sport` if given. */
  async function fromTemplate(id: string, sport: Sport | null = null) {
    try {
      const z = await api.zoneSetsPropose(id, null, isoDate(new Date()));
      editing = { ...z, sport: sport ?? z.sport };
      picking = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function save(z: ZoneSet, asNew: boolean) {
    try {
      await api.zoneSetsUpsert(asNew ? { ...z, id: null, source: "manual" } : z);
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
</script>

<section>
  <div class="row">
    <h3 class="grow">Zones</h3>
    <button onclick={() => (picking = { kind: "hr", sport: null })}>New zone set…</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <table>
    <thead><tr><th>From</th><th>Sport</th><th>Kind</th><th>Zones start at</th><th></th></tr></thead>
    <tbody>
      {#each sets as z (z.id)}
        <tr>
          <td>{z.valid_from}</td>
          <td>{z.sport ? SPORT_LABELS[z.sport] : "All"}{z.sub_sport ? ` · ${z.sub_sport}` : ""}</td>
          <td>{KIND_LABELS[z.kind]}</td>
          <td class="muted rules">{z.names.map((n, i) => `${n} ${boundText(z.bounds[i], z.kind, $units)}`).join(", ")}</td>
          <td><button onclick={() => (editing = $state.snapshot(z))}>Edit</button> <button class="danger" onclick={() => remove(z)}>✕</button></td>
        </tr>
      {:else}
        <tr><td colspan="5" class="muted">No zone sets yet.</td></tr>
      {/each}
    </tbody>
  </table>
</section>

{#if picking}
  <ZoneTemplatePicker
    {templates}
    {thresholds}
    kind={picking.kind}
    sport={picking.sport}
    onpick={(t, sport) => fromTemplate(t.id, sport)}
    oncancel={() => (picking = null)}
  />
{/if}

{#if editing}
  {#key editing}
    <ZoneSetEditor zoneSet={editing} {thresholds} onsave={save} oncancel={() => (editing = null)} />
  {/key}
{/if}

<style>
  .rules {
    white-space: normal;
  }
</style>
