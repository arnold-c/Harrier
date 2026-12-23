<script lang="ts">
  // Single-value thresholds arranged as per-sport tables, grouped by
  // (valid_from, source) so values imported or saved together share a row
  // while same-date values from different sources split across separate rows.
  import { api, errorMessage } from "../../api/client";
  import type { Sport, Threshold, ThresholdKind } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import {
    SOURCE_COLOURS,
    SOURCE_LABELS,
    THRESHOLD_KINDS,
    THRESHOLD_SHORT_LABELS,
    fromInput,
    groupThresholdsBySport,
    inputUnit,
    toInput,
    type SourceKind,
    type ThresholdDateRow,
    type ThresholdSportTable,
  } from "../../lib/thresholds";
  import { bumpData, dataVersion, sportUnits } from "../../state/context";
  import type { Units } from "../../lib/format";
  import { scopePaceUnit, speedOverrides } from "../../lib/pace";
  import type { PaceUnit } from "../../lib/pace";
  import { openOverlay } from "../../state/history";

  let thresholds = $state<Threshold[]>([]);
  let error = $state<string | null>(null);
  /** The threshold being edited, with the units and pace unit its text is typed in, which stay put if its sport changes. */
  let editing = $state<{ t: Threshold; text: string; units: Units; pace: PaceUnit } | null>(null);
  const unitsOf = (t: Pick<Threshold, "sport" | "sub_sport">) => $sportUnits(t.sport, t.sub_sport);
  /** The pace unit of a threshold's sport, as Settings → Units sets it. */
  const paceOf = (t: Pick<Threshold, "sport" | "sub_sport">) => {
    void $speedOverrides;
    return scopePaceUnit(t.sport, t.sub_sport, unitsOf(t));
  };

  $effect(() => {
    void $dataVersion;
    api.thresholdsList().then((t) => (thresholds = t)).catch((e) => (error = errorMessage(e)));
  });

  const tables = $derived(groupThresholdsBySport(thresholds));

  const label = (k: ThresholdKind) => THRESHOLD_KINDS.find((x) => x.kind === k)?.label ?? k;
  const sportHeading = (sport: Sport | null, sub: string | null) =>
    `${sport ? SPORT_LABELS[sport] : "All sports"}${sub ? ` · ${sub}` : ""}`;

  function add(sport: Sport | null = "bike", sub_sport: string | null = null, kind: ThresholdKind = "ftp", valid_from = isoDate(new Date())) {
    const scope = { sport, sub_sport };
    editing = {
      t: { id: null, sport, sub_sport, kind, value: 0, valid_from, source: "manual" },
      text: "",
      units: unitsOf(scope),
      pace: paceOf(scope),
    };
  }

  function editCell(t: Threshold) {
    const [units, pace] = [unitsOf(t), paceOf(t)];
    editing = { t: { ...t }, text: toInput(t.kind, t.value, units, pace), units, pace };
  }

  async function save() {
    if (!editing) return;
    const value = fromInput(editing.t.kind, editing.text, editing.units, editing.pace);
    if (value === null) {
      error = `Enter the value in ${inputUnit(editing.t.kind, editing.units, editing.pace)}.`;
      return;
    }
    try {
      await api.thresholdsUpsert({ ...editing.t, value, source: editing.t.id ? editing.t.source : "manual" });
      editing = null;
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function removeItem(t: Threshold) {
    const [units, pace] = [unitsOf(t), paceOf(t)];
    const shown = `${toInput(t.kind, t.value, units, pace)} ${inputUnit(t.kind, units, pace)}`;
    if (!t.id || !(await askConfirm(`Delete ${label(t.kind)} (${shown}) from ${t.valid_from}?`, { action: "Delete", danger: true }))) {
      return;
    }
    try {
      await api.thresholdsDelete(t.id);
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function removeRow(table: ThresholdSportTable, row: ThresholdDateRow) {
    const ids = row.items.map((t) => t.id).filter((id): id is number => id !== null);
    if (ids.length === 0) return;
    const msg =
      ids.length === 1
        ? `Delete ${SOURCE_LABELS[row.sourceKind]} ${label(row.items[0].kind)} from ${row.valid_from} (${sportHeading(table.sport, table.sub_sport)})?`
        : `Delete all ${ids.length} ${SOURCE_LABELS[row.sourceKind]} thresholds on ${row.valid_from} for ${sportHeading(table.sport, table.sub_sport)}?`;
    if (!(await askConfirm(msg, { action: "Delete row", danger: true }))) return;
    try {
      for (const id of ids) {
        await api.thresholdsDelete(id);
      }
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<section class="tile-section">
  <div class="section-header">
    <div class="row header">
      <h3 class="grow">Thresholds</h3>
      <div class="legend row" aria-label="Source colour key">
        {#each (["fit", "gc", "manual"] as SourceKind[]) as sk (sk)}
          <span class="legend-item">
            <span class="swatch" style:background={SOURCE_COLOURS[sk]}></span>
            {SOURCE_LABELS[sk]}
          </span>
        {/each}
      </div>
      <button type="button" onclick={() => openOverlay({ kind: "cp-timeline" })}>CP timeline…</button>
      <button type="button" onclick={() => add()}>Add threshold</button>
    </div>
    <p class="muted intro">
      Each value applies from its date until superseded. Same-date values from different sources are split onto separate rows for comparison; click any cell to edit, × to remove one value, or ✕ to remove the entire row.
    </p>
    {#if error}<p class="error">{error}</p>{/if}
  </div>

  <div class="section-body">
    {#each tables as table (table.key)}
      {@const u = unitsOf(table)}
      {@const pace = paceOf(table)}
      <div class="sport-block">
        <div class="row sport-head">
          <h4 class="grow">{sportHeading(table.sport, table.sub_sport)}</h4>
          <button
            type="button"
            class="mini"
            onclick={() => add(table.sport, table.sub_sport, table.columns[0] ?? "ftp")}
          >+ Add</button>
        </div>
        <table class="th-table">
          <thead>
            <tr>
              <th class="col-date">Date</th>
              <th class="col-source">Source</th>
              {#each table.columns as kind (kind)}
                <th class="num" title={label(kind)}>
                  {THRESHOLD_SHORT_LABELS[kind]}
                  <span class="th-unit">{inputUnit(kind, u, pace)}</span>
                </th>
              {/each}
              <th class="col-actions"></th>
            </tr>
          </thead>
          <tbody>
            {#each table.rows as row (row.key)}
              <tr class={`src-${row.sourceKind}`}>
                <td class="col-date">{row.valid_from}</td>
                <td class="col-source">
                  <span
                    class={`source-pill pill-${row.sourceKind}`}
                    title={row.rawSources.join(", ")}
                  >{SOURCE_LABELS[row.sourceKind]}</span>
                </td>
                {#each table.columns as kind (kind)}
                  {@const item = row.cells[kind]}
                  <td class="num value-cell">
                    {#if item}
                      <span class="cell-wrap">
                        <button
                          type="button"
                          class="cell-edit"
                          onclick={() => editCell(item)}
                          title={`Edit ${label(kind)} (${toInput(kind, item.value, u, pace)} ${inputUnit(kind, u, pace)} · ${item.source})`}
                        >
                          {toInput(kind, item.value, u, pace)}
                        </button>
                        <button
                          type="button"
                          class="cell-del"
                          onclick={() => removeItem(item)}
                          title={`Delete ${label(kind)} on ${row.valid_from}`}
                          aria-label={`Delete ${label(kind)} on ${row.valid_from}`}
                        >×</button>
                      </span>
                    {:else}
                      <button
                        type="button"
                        class="cell-empty"
                        onclick={() => add(table.sport, table.sub_sport, kind, row.valid_from)}
                        title={`Add ${label(kind)} on ${row.valid_from}`}
                        aria-label={`Add ${label(kind)} on ${row.valid_from}`}
                      >–</button>
                    {/if}
                  </td>
                {/each}
                <td class="col-actions">
                  <button
                    type="button"
                    class="mini danger"
                    onclick={() => removeRow(table, row)}
                    title={`Delete all ${row.items.length} value${row.items.length === 1 ? "" : "s"} in this row`}
                  >✕</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else}
      <p class="muted empty-msg">No thresholds yet. Add FTP or CP for power metrics, LTHR with max and resting HR for hrTSS.</p>
    {/each}
  </div>
</section>

{#if editing}
  <div class="modal-backdrop" use:escapeClose={() => (editing = null)}>
    <div class="modal form">
      <h3>{editing.t.id ? "Edit" : "New"} threshold</h3>
      <label>Sport
        <select bind:value={editing.t.sport}>
          <option value={null}>All sports</option>
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
        </select>
      </label>
      <label>Sub-sport <input value={editing.t.sub_sport ?? ""} oninput={(e) => (editing!.t.sub_sport = (e.target as HTMLInputElement).value || null)} placeholder="optional, e.g. indoor_cycling" /></label>
      <label>Kind
        <select bind:value={editing.t.kind}>
          {#each THRESHOLD_KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}
        </select>
      </label>
      <label>Value ({inputUnit(editing.t.kind, editing.units, editing.pace)}) <input bind:value={editing.text} /></label>
      <label>Valid from <input type="date" bind:value={editing.t.valid_from} /></label>
      <div class="row"><span class="grow"></span><button type="button" onclick={() => (editing = null)}>Cancel</button><button type="button" class="primary" onclick={save}>Save</button></div>
    </div>
  </div>
{/if}

<style>
  .tile-section {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .section-header {
    flex: none;
    padding: 8px 12px 6px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }
  .section-header h3 {
    margin: 0;
  }
  .intro {
    margin: 4px 0 0;
    font-size: calc(11.5px * var(--font-scale, 1));
  }
  .section-body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 0 12px 10px;
  }
  .empty-msg {
    margin: 10px 0;
  }
  .header {
    gap: 10px;
    flex-wrap: wrap;
    align-items: center;
  }
  .legend {
    gap: 10px;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .legend-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--muted);
  }
  .swatch {
    width: 9px;
    height: 9px;
    border-radius: 2px;
    display: inline-block;
  }
  .sport-block {
    margin: 0 0 14px;
  }
  .sport-head {
    position: sticky;
    top: 0;
    z-index: 3;
    height: 28px;
    align-items: center;
    background: var(--panel);
    padding-top: 4px;
  }
  .sport-head h4 {
    margin: 0;
    font-size: calc(13px * var(--font-scale, 1));
  }
  .th-table {
    width: 100%;
    border-collapse: separate;
    border-spacing: 0;
    border: 1px solid var(--border);
    border-radius: 6px;
    font-variant-numeric: tabular-nums;
  }
  .th-table th,
  .th-table td {
    padding: 5px 8px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
  }
  .th-table tbody tr:last-child td {
    border-bottom: none;
  }
  .th-table thead th {
    position: sticky;
    top: 28px;
    z-index: 2;
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--muted);
    text-align: left;
    background: var(--panel-2, var(--panel));
  }
  .th-table thead th:first-child {
    border-top-left-radius: 5px;
  }
  .th-table thead th:last-child {
    border-top-right-radius: 5px;
  }
  .th-table thead th.num {
    text-align: right;
  }
  .th-unit {
    display: block;
    font-weight: 400;
    font-size: calc(10px * var(--font-scale, 1));
    opacity: 0.8;
  }
  .col-date {
    width: 104px;
  }
  .col-source {
    width: 72px;
  }
  .col-actions {
    width: 34px;
    text-align: right;
  }
  .src-fit {
    background: rgba(89, 161, 79, 0.11);
  }
  .src-fit td:first-child {
    box-shadow: inset 3px 0 0 #59a14f;
  }
  .src-gc {
    background: rgba(78, 121, 167, 0.13);
  }
  .src-gc td:first-child {
    box-shadow: inset 3px 0 0 #4e79a7;
  }
  .src-manual {
    background: rgba(225, 87, 89, 0.1);
  }
  .src-manual td:first-child {
    box-shadow: inset 3px 0 0 #e15759;
  }
  .source-pill {
    display: inline-block;
    font-size: calc(10px * var(--font-scale, 1));
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    border: 1px solid transparent;
  }
  .pill-fit {
    color: #59a14f;
    border-color: rgba(89, 161, 79, 0.55);
    background: rgba(89, 161, 79, 0.14);
  }
  .pill-gc {
    color: #4e79a7;
    border-color: rgba(78, 121, 167, 0.55);
    background: rgba(78, 121, 167, 0.16);
  }
  .pill-manual {
    color: #e15759;
    border-color: rgba(225, 87, 89, 0.55);
    background: rgba(225, 87, 89, 0.14);
  }
  .value-cell {
    text-align: right;
  }
  .cell-wrap {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .cell-edit {
    background: transparent;
    border: 1px solid transparent;
    padding: 1px 5px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .cell-edit:hover {
    border-color: var(--border);
    background: var(--selection);
  }
  .cell-del {
    background: transparent;
    border: none;
    padding: 0 3px;
    font-size: calc(12px * var(--font-scale, 1));
    line-height: 1;
    color: var(--muted);
    opacity: 0.45;
    cursor: pointer;
  }
  .value-cell:hover .cell-del,
  .cell-del:focus-visible {
    opacity: 1;
  }
  .cell-del:hover {
    color: var(--danger, #e15759);
  }
  .cell-empty {
    background: transparent;
    border: 1px solid transparent;
    padding: 1px 6px;
    color: var(--muted);
    opacity: 0.45;
    cursor: pointer;
  }
  .cell-empty:hover {
    opacity: 1;
    border-color: var(--border);
    background: var(--selection);
  }
  .mini {
    padding: 1px 6px;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .form label {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px;
    margin-bottom: 6px;
    align-items: center;
  }
</style>
