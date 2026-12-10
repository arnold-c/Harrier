<script lang="ts">
  // Dated thresholds as a timeline per sport and kind. Saving one marks
  // metrics from its valid-from date stale and recomputes them.
  import { api, errorMessage } from "../../api/client";
  import type { SavedCpFit, Sport, Threshold, ThresholdKind } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import { THRESHOLD_KINDS, fromInput, inputUnit, toInput } from "../../lib/thresholds";
  import { bumpData, dataVersion, units } from "../../state/context";
  import CpFitDialog from "../overview/CpFitDialog.svelte";
  import CpTimelineGanttModal from "../overview/CpTimelineGanttModal.svelte";

  let thresholds = $state<Threshold[]>([]);
  let error = $state<string | null>(null);
  let editing = $state<{ t: Threshold; text: string } | null>(null);
  let showCpTimeline = $state(false);
  let inspectingFit = $state<SavedCpFit | null>(null);

  $effect(() => {
    void $dataVersion;
    api.thresholdsList().then((t) => (thresholds = t)).catch((e) => (error = errorMessage(e)));
  });

  const groups = $derived.by(() => {
    const key = (t: Threshold) => `${t.sport ?? "all"}|${t.sub_sport ?? ""}|${t.kind}`;
    const map = new Map<string, Threshold[]>();
    for (const t of thresholds) map.set(key(t), [...(map.get(key(t)) ?? []), t]);
    return [...map.values()].map((ts) => ts.sort((a, b) => b.valid_from.localeCompare(a.valid_from)));
  });

  const label = (k: ThresholdKind) => THRESHOLD_KINDS.find((x) => x.kind === k)?.label ?? k;

  function add() {
    editing = {
      t: { id: null, sport: "bike", sub_sport: null, kind: "ftp", value: 0, valid_from: isoDate(new Date()), source: "manual" },
      text: "",
    };
  }

  async function save() {
    if (!editing) return;
    const value = fromInput(editing.t.kind, editing.text, $units);
    if (value === null) {
      error = `Enter the value in ${inputUnit(editing.t.kind, $units)}.`;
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

  async function remove(t: Threshold) {
    if (!t.id || !(await askConfirm(`Delete ${label(t.kind)} from ${t.valid_from}?`, { action: "Delete", danger: true }))) return;
    await api.thresholdsDelete(t.id);
    bumpData();
  }
</script>

<section>
  <div class="row">
    <h3 class="grow">Thresholds</h3>
    <button onclick={() => (showCpTimeline = true)}>CP timeline…</button>
    <button onclick={add}>Add threshold</button>
  </div>
  <p class="muted">Each value applies from its date until the next one. Sub-sport values beat sport values, which beat all-sport values.</p>
  {#if error}<p class="error">{error}</p>{/if}
  {#each groups as g (g[0].id)}
    {@const first = g[0]}
    <div class="group">
      <b>{first.sport ? SPORT_LABELS[first.sport] : "All sports"}{first.sub_sport ? ` · ${first.sub_sport}` : ""} · {label(first.kind)}</b>
      <ol class="timeline">
        {#each g as t, i (t.id)}
          <li class:current={i === 0}>
            <span class="value">{toInput(t.kind, t.value, $units)} {inputUnit(t.kind, $units)}</span>
            <span class="muted">from {t.valid_from}{t.source.startsWith("cp_fit") ? " · from a CP fit" : ""}</span>
            <button class="mini" onclick={() => (editing = { t: { ...t }, text: toInput(t.kind, t.value, $units) })}>✎</button>
            <button class="mini danger" onclick={() => remove(t)}>✕</button>
          </li>
        {/each}
      </ol>
    </div>
  {:else}
    <p class="muted">No thresholds yet. Add FTP or CP for power metrics, LTHR with max and resting HR for hrTSS.</p>
  {/each}
</section>

{#if showCpTimeline}
  <CpTimelineGanttModal
    onclose={() => (showCpTimeline = false)}
    onopenfit={(f) => {
      showCpTimeline = false;
      inspectingFit = f;
    }}
  />
{/if}

{#if inspectingFit}
  <CpFitDialog initialFit={inspectingFit} onclose={() => (inspectingFit = null)} />
{/if}

{#if editing}
  <div class="modal-backdrop">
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
      <label>Value ({inputUnit(editing.t.kind, $units)}) <input bind:value={editing.text} /></label>
      <label>Valid from <input type="date" bind:value={editing.t.valid_from} /></label>
      <div class="row"><span class="grow"></span><button onclick={() => (editing = null)}>Cancel</button><button class="primary" onclick={save}>Save</button></div>
    </div>
  </div>
{/if}

<style>
  .group {
    margin: 8px 0;
  }
  .timeline {
    list-style: none;
    padding-left: 12px;
    margin: 4px 0;
    border-left: 2px solid var(--border);
  }
  .timeline li {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .timeline li.current .value {
    font-weight: 700;
  }
  .value {
    min-width: 100px;
  }
  .mini {
    padding: 0 5px;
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
