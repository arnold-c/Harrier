<script lang="ts">
  // Dated zone sets organised first by type (Heart rate / Power / Pace),
  // then stacked vertically by sport (row = date coloured by source,
  // columns = Z1..ZN).
  import { api, errorMessage } from "../../api/client";
  import type { Sport, Threshold, ZoneKind, ZoneSet, ZoneTemplate } from "../../api/client";
  import { athleteFocus } from "../../app/athlete";
  import { askConfirm } from "../../lib/ask";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import {
    SOURCE_COLOURS,
    SOURCE_LABELS,
    groupZoneSetsByKindAndSport,
    type SourceKind,
  } from "../../lib/thresholds";
  import { boundText, boundValue, isFixed, kindUnit, valueText } from "../../lib/zone-rules";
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

  const sections = $derived(groupZoneSetsByKindAndSport(sets));

  const sportHeading = (sport: Sport | null, sub: string | null) =>
    `${sport ? SPORT_LABELS[sport] : "All sports"}${sub ? ` · ${sub}` : ""}`;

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
    const label = `${sportHeading(z.sport, z.sub_sport)} ${z.kind.toUpperCase()} zones from ${z.valid_from}`;
    if (!z.id || !(await askConfirm(`Delete ${label}?`, { action: "Delete", danger: true }))) return;
    try {
      await api.zoneSetsDelete(z.id);
      error = null;
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function resolvedLabel(z: ZoneSet, i: number): string | null {
    const b = z.bounds[i];
    if (!b || isFixed(b)) return null;
    const v = boundValue(b, { thresholds, sport: z.sport, sub: z.sub_sport, date: z.valid_from });
    if (v === null) return null;
    const txt = valueText(z.kind, v, $units);
    return txt ? `${txt} ${kindUnit(z.kind, $units)}` : null;
  }

  function isGenericZoneName(name: string | undefined, index: number): boolean {
    if (!name) return true;
    return name.trim().toLowerCase() === `z${index + 1}`;
  }
</script>

<section>
  <div class="row header">
    <h3 class="grow">Zones</h3>
    <div class="legend row" aria-label="Source colour key">
      {#each (["fit", "gc", "manual"] as SourceKind[]) as sk (sk)}
        <span class="legend-item">
          <span class="swatch" style:background={SOURCE_COLOURS[sk]}></span>
          {SOURCE_LABELS[sk]}
        </span>
      {/each}
    </div>
    <button type="button" onclick={() => (picking = { kind: "hr", sport: null })}>New zone set…</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}

  {#each sections as sec (sec.kind)}
    <div class="kind-section">
      <div class="row kind-head">
        <h4 class="grow">{sec.label}</h4>
        <button type="button" class="mini" onclick={() => (picking = { kind: sec.kind, sport: null })}>
          + New {sec.label.toLowerCase()} zones
        </button>
      </div>

      {#each sec.tables as table (table.key)}
        {@const zoneIndices = Array.from({ length: table.maxZones }, (_, i) => i)}
        <div class="sport-block">
          <div class="row sport-head">
            <h5 class="grow">{sportHeading(table.sport, table.sub_sport)}</h5>
            <button
              type="button"
              class="mini"
              onclick={() => (picking = { kind: table.kind, sport: table.sport })}
            >+ Add</button>
          </div>
          <div class="table-wrap">
            <table class="zone-table">
              <thead>
                <tr>
                  <th class="col-date">Date</th>
                  <th class="col-source">Source</th>
                  {#each zoneIndices as zi (zi)}
                    <th class="col-zone">Z{zi + 1}</th>
                  {/each}
                  <th class="col-actions"></th>
                </tr>
              </thead>
              <tbody>
                {#each table.rows as row (row.set.id ?? `${row.set.valid_from}-${row.sourceKind}`)}
                  {@const z = row.set}
                  <tr class={`src-${row.sourceKind}`}>
                    <td class="col-date">{z.valid_from}</td>
                    <td class="col-source">
                      <span
                        class={`source-pill pill-${row.sourceKind}`}
                        title={z.source}
                      >{SOURCE_LABELS[row.sourceKind]}</span>
                    </td>
                    {#each zoneIndices as zi (zi)}
                      {@const bound = z.bounds[zi]}
                      {@const name = z.names[zi]}
                      {@const resolved = resolvedLabel(z, zi)}
                      <td class="col-zone">
                        {#if bound}
                          <button
                            type="button"
                            class="zone-cell-btn"
                            onclick={() => (editing = $state.snapshot(z))}
                            title={`${name ?? `Z${zi + 1}`}: starts at ${boundText(bound, z.kind, $units)}${resolved ? ` (${resolved})` : ""} — click to edit`}
                          >
                            <span class="zone-bound">{boundText(bound, z.kind, $units)}</span>
                            {#if resolved}
                              <span class="zone-sub">{resolved}</span>
                            {:else if !isGenericZoneName(name, zi)}
                              <span class="zone-sub">{name}</span>
                            {/if}
                          </button>
                        {:else}
                          <span class="muted">–</span>
                        {/if}
                      </td>
                    {/each}
                    <td class="col-actions">
                      <button type="button" class="mini" onclick={() => (editing = $state.snapshot(z))}>Edit</button>
                      <button type="button" class="mini danger" onclick={() => remove(z)} title="Delete zone set">✕</button>
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </div>
      {/each}
    </div>
  {:else}
    <p class="muted">No zone sets yet.</p>
  {/each}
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
  .kind-section {
    margin: 16px 0;
  }
  .kind-head {
    align-items: center;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
    margin-bottom: 8px;
  }
  .kind-head h4 {
    margin: 0;
    font-size: calc(14px * var(--font-scale, 1));
  }
  .sport-block {
    margin: 10px 0 14px;
  }
  .sport-head {
    align-items: center;
    margin-bottom: 4px;
  }
  .sport-head h5 {
    margin: 0;
    font-size: calc(12px * var(--font-scale, 1));
    color: var(--muted);
    font-weight: 600;
  }
  .table-wrap {
    overflow-x: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .zone-table {
    width: 100%;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  .zone-table th,
  .zone-table td {
    padding: 5px 8px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
    vertical-align: middle;
  }
  .zone-table tbody tr:last-child td {
    border-bottom: none;
  }
  .zone-table thead th {
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--muted);
    text-align: left;
    background: var(--bg-soft, rgba(128, 128, 128, 0.06));
  }
  .col-date {
    width: 104px;
  }
  .col-source {
    width: 72px;
  }
  .col-actions {
    width: 82px;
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
  .zone-cell-btn {
    display: inline-flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    background: transparent;
    border: 1px solid transparent;
    padding: 2px 5px;
    text-align: left;
    cursor: pointer;
    line-height: 1.2;
  }
  .zone-cell-btn:hover {
    border-color: var(--border);
    background: var(--selection);
  }
  .zone-bound {
    font-size: calc(11.5px * var(--font-scale, 1));
    font-weight: 600;
  }
  .zone-sub {
    font-size: calc(10px * var(--font-scale, 1));
    color: var(--muted);
  }
  .mini {
    padding: 1px 6px;
    font-size: calc(11px * var(--font-scale, 1));
  }
</style>
