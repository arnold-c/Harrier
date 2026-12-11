<script lang="ts">
  // Body-metric CSV import: pick a file, see the first rows, map columns to
  // a date, an optional time and metric kinds with units, then import. The
  // mapping is remembered for files with the same columns.
  import { api, errorMessage } from "../../api/client";
  import type { BodyCsvMapping, BodyCsvPreview, BodyCsvResult } from "../../api/client";
  import { pickFile } from "../../lib/dialog";
  import { escapeClose } from "../../lib/escape";
  import { bumpData } from "../../state/context";

  let { onclose }: { onclose: () => void } = $props();

  let path = $state<string | null>(null);
  let preview = $state<BodyCsvPreview | null>(null);
  let mapping = $state<BodyCsvMapping | null>(null);
  let overwrite = $state(false);
  let result = $state<BodyCsvResult | null>(null);
  let error = $state<string | null>(null);

  const KINDS: [string, string[]][] = [
    ["weight", ["kg", "lb"]],
    ["body_fat", ["%"]],
    ["resting_hr", ["bpm"]],
    ["hrv", ["ms"]],
    ["sleep_h", ["h", "min"]],
  ];

  async function choose() {
    path = await pickFile("CSV", ["csv", "txt", "tsv"]);
    if (!path) return;
    try {
      preview = await api.bodyCsvPreview(path);
      mapping = $state.snapshot(preview.saved ?? preview.preview.guess);
      result = null;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function roleOf(col: number): string {
    if (!mapping) return "";
    if (mapping.date_column === col) return "date";
    if (mapping.time_column === col) return "time";
    const m = mapping.metrics.find((x) => x.column === col);
    return m ? `${m.kind}|${m.unit}` : "";
  }

  function setRole(col: number, role: string) {
    if (!mapping) return;
    mapping.metrics = mapping.metrics.filter((m) => m.column !== col);
    if (mapping.time_column === col) mapping.time_column = null;
    if (role === "date") mapping.date_column = col;
    else if (role === "time") mapping.time_column = col;
    else if (role) {
      const [kind, unit] = role.split("|");
      mapping.metrics = [...mapping.metrics, { column: col, kind, unit }];
    }
  }

  async function run() {
    if (!path || !mapping) return;
    try {
      result = await api.bodyCsvImport(path, mapping, overwrite);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal wide">
    <div class="row"><h3 class="grow">Import body metrics from CSV</h3><button onclick={onclose}>Close</button></div>
    <div class="row"><button onclick={choose}>Choose file…</button><span class="muted">{path ?? ""}</span></div>
    {#if error}<p class="error">{error}</p>{/if}
    {#if preview && mapping}
      {#if preview.saved}<p class="muted">Using the mapping saved for files with these columns.</p>{/if}
      <div class="scroll">
        <table>
          <thead>
            <tr>
              {#each preview.preview.headers as h, i (i)}
                <th>
                  <div>{h}</div>
                  <select value={roleOf(i)} onchange={(e) => setRole(i, (e.target as HTMLSelectElement).value)}>
                    <option value="">ignore</option>
                    <option value="date">date</option>
                    <option value="time">time</option>
                    {#each KINDS as [k, us] (k)}
                      {#each us as u (u)}<option value={`${k}|${u}`}>{k} ({u})</option>{/each}
                    {/each}
                  </select>
                </th>
              {/each}
            </tr>
          </thead>
          <tbody>
            {#each preview.preview.rows as row, r (r)}
              <tr>{#each row as cell, c (c)}<td>{cell}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="row">
        <label>Date format <input placeholder="detect (e.g. %d/%m/%Y)" value={mapping.date_format ?? ""} oninput={(e) => (mapping!.date_format = (e.target as HTMLInputElement).value || null)} /></label>
        <label><input type="checkbox" bind:checked={overwrite} /> Overwrite existing values for the same day</label>
        <span class="grow"></span>
        <button class="primary" onclick={run} disabled={mapping.metrics.length === 0}>Import</button>
      </div>
    {/if}
    {#if result}
      <p><b>{result.added}</b> added, <b>{result.skipped}</b> skipped, <b>{result.overwritten}</b> overwritten.</p>
      {#each result.errors.slice(0, 20) as e (e.row)}<p class="error">Row {e.row}: {e.message}</p>{/each}
      {#if result.errors.length > 20}<p class="muted">…and {result.errors.length - 20} more</p>{/if}
    {/if}
  </div>
</div>

<style>
  .wide {
    width: 80vw;
  }
  .scroll {
    overflow: auto;
    max-height: 45vh;
    margin: 8px 0;
  }
  th select {
    font-size: calc(11px * var(--font-scale, 1));
  }
</style>
