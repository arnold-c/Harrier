<script lang="ts">
  // Custom Rhai metrics: write, validate against the selected activity, save.
  import { api, errorMessage } from "../../api/client";
  import type { CustomMetricDef, Diagnostics, Sport, Unit } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS } from "../../lib/format";
  import { metricInfos } from "../../lib/metrics";
  import { bumpData, dataVersion, selectedActivity } from "../../state/context";

  let list = $state<CustomMetricDef[]>([]);
  let editing = $state<CustomMetricDef | null>(null);
  let diag = $state<Diagnostics | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    void $dataVersion;
    api.customMetricsList().then((l) => (list = l)).catch((e) => (error = errorMessage(e)));
  });

  const EXAMPLE = `// Minutes above 90% of FTP (streams are 1 Hz)
let ftp = threshold("ftp");
let p = channel("power");
p.filter(|w| w > 0.9 * ftp).len().to_float() / 60.0`;

  const UNITS: Unit[] = ["count", "score", "seconds", "metres", "watts", "watts_per_kg", "bpm", "kilograms", "percent", "ratio", "kilojoules"];

  function create() {
    editing = { key: "", name: "", unit: "score", sports: [], script: EXAMPLE, version: 0 };
    diag = null;
  }

  async function validate() {
    if (!editing) return;
    try {
      diag = await api.customMetricsValidate(editing, $selectedActivity);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function save() {
    if (!editing) return;
    try {
      await api.customMetricsSave(editing);
      editing = null;
      diag = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function remove(m: CustomMetricDef) {
    if (!(await askConfirm(`Delete the metric “${m.name}”?`, { action: "Delete", danger: true }))) return;
    await api.customMetricsDelete(m.key);
    bumpData();
  }

  function toggleSport(s: Sport) {
    if (!editing) return;
    editing.sports = editing.sports.includes(s) ? editing.sports.filter((x) => x !== s) : [...editing.sports, s];
  }
</script>

<section>
  <div class="row"><h3 class="grow">Custom metrics</h3><button onclick={create}>New metric</button></div>
  <p class="muted">
    Short Rhai scripts run once per activity. Helpers: <code>channel("power")</code> (recorded samples),
    <code>channel_raw("power")</code> (one per second, <code>()</code> in gaps), <code>threshold("ftp")</code>,
    <code>metric("np")</code>, <code>weight()</code>, <code>duration()</code>, <code>moving_time()</code>,
    <code>distance()</code>, <code>rpe()</code>, <code>sport()</code>, <code>sets()</code>. Missing values are <code>()</code>.
    {$metricInfos.length} metrics are available to <code>metric()</code>.
  </p>
  {#if error}<p class="error">{error}</p>{/if}
  <table>
    <tbody>
      {#each list as m (m.key)}
        <tr>
          <td><b>{m.name}</b> <span class="muted">{m.key} · v{m.version}</span></td>
          <td>{m.unit}</td>
          <td class="muted">{m.sports.length ? m.sports.join(", ") : "all sports"}</td>
          <td><button onclick={() => (editing = { ...m })}>Edit</button> <button class="danger" onclick={() => remove(m)}>✕</button></td>
        </tr>
      {:else}
        <tr><td class="muted">No custom metrics yet.</td></tr>
      {/each}
    </tbody>
  </table>
</section>

{#if editing}
  <div class="modal-backdrop" use:escapeClose={() => (editing = null)}>
    <div class="modal editor">
      <h3>{editing.version ? "Edit" : "New"} metric</h3>
      <div class="form">
        <label>Key <input bind:value={editing.key} disabled={editing.version > 0} placeholder="mins_above_90" /></label>
        <label>Name <input bind:value={editing.name} /></label>
        <label>Unit <select bind:value={editing.unit}>{#each UNITS as u (u)}<option value={u}>{u}</option>{/each}</select></label>
        <div class="row sports">
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}
            <label><input type="checkbox" checked={editing.sports.includes(k as Sport)} onchange={() => toggleSport(k as Sport)} /> {l}</label>
          {/each}
        </div>
      </div>
      <textarea rows="12" spellcheck="false" bind:value={editing.script}></textarea>
      {#if diag}
        {#if diag.ok}
          <p>✓ Compiles.{#if diag.sample_value !== null} Value on the selected activity: <b>{diag.sample_value.toFixed(3)}</b>{/if}</p>
        {:else}
          {#each diag.errors as e (e)}<p class="error">{e}</p>{/each}
        {/if}
      {/if}
      <div class="row">
        <button onclick={validate}>Check{$selectedActivity ? " on the selected activity" : ""}</button>
        <span class="grow"></span>
        <button onclick={() => (editing = null)}>Cancel</button>
        <button class="primary" onclick={save}>Save</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .editor {
    width: 640px;
  }
  textarea {
    width: 100%;
    font-family: var(--mono);
    font-size: calc(12px * var(--font-scale, 1));
    margin: 8px 0;
  }
  .form {
    display: grid;
    gap: 6px;
  }
  .form label {
    display: grid;
    grid-template-columns: 80px 1fr;
    gap: 8px;
    align-items: center;
  }
  .sports {
    flex-wrap: wrap;
  }
  .sports label {
    display: flex;
  }
</style>
