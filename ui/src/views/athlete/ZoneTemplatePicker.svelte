<script lang="ts">
  // Starting a zone set: choose the kind, the sport, what the zones are
  // based on (offered only once its thresholds exist) and the system, with
  // a preview of the zones at today's thresholds. The chosen set then opens
  // in the editor.
  import { untrack } from "svelte";
  import type { Sport, Threshold, ZoneKind, ZoneTemplate } from "../../api/client";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, isoDate } from "../../lib/format";
  import { THRESHOLD_KINDS } from "../../lib/thresholds";
  import { boundText, boundValue, kindUnit, neededThresholds, refValue, valueText } from "../../lib/zone-rules";
  import type { Where } from "../../lib/zone-rules";
  import { scopePaceUnit, speedOverrides } from "../../lib/pace";
  import { sportUnits } from "../../state/context";

  let {
    templates,
    thresholds,
    kind: startKind = "hr",
    sport: startSport = null,
    onpick,
    oncancel,
  }: {
    templates: ZoneTemplate[];
    thresholds: Threshold[];
    kind?: ZoneKind;
    sport?: Sport | null;
    onpick: (t: ZoneTemplate, sport: Sport | null) => void;
    oncancel: () => void;
  } = $props();

  const KINDS: { kind: ZoneKind; label: string }[] = [
    { kind: "hr", label: "Heart rate" },
    { kind: "power", label: "Power" },
    { kind: "pace", label: "Pace" },
  ];

  let kind = $state<ZoneKind>(untrack(() => startKind));
  let sport = $state<Sport | null>(untrack(() => startSport));
  let basis = $state<string | null>(null);
  let chosen = $state<string | null>(null);

  const where = $derived<Where>({ thresholds, sport, sub: null, date: isoDate(new Date()) });
  const units = $derived($sportUnits(sport));
  const pace = $derived.by(() => {
    void $speedOverrides;
    return scopePaceUnit(sport, null, units);
  });
  const label = (k: string) => THRESHOLD_KINDS.find((t) => t.kind === k)?.label ?? k;

  /** Thresholds a template needs that are not set for the sport today. */
  function missing(t: ZoneTemplate): string[] {
    return neededThresholds(t.bounds)
      .filter((k) => refValue(k, where) === null)
      .map(label);
  }

  const fitting = $derived(templates.filter((t) => t.kind === kind && (sport === null || t.sport === null || t.sport === sport)));
  const bases = $derived(
    [...new Set(fitting.map((t) => t.basis))].map((b) => {
      const first = fitting.find((t) => t.basis === b)!;
      return { basis: b, missing: missing(first) };
    }),
  );
  const systems = $derived(fitting.filter((t) => t.basis === basis));
  const template = $derived(systems.find((t) => t.id === chosen) ?? null);

  // Keep the choices valid as the kind and sport change.
  $effect(() => {
    if (!bases.some((b) => b.basis === basis)) basis = (bases.find((b) => !b.missing.length) ?? bases[0])?.basis ?? null;
  });
  $effect(() => {
    if (!systems.some((t) => t.id === chosen)) chosen = systems[0]?.id ?? null;
  });
</script>

<div class="modal-backdrop" use:escapeClose={oncancel}>
  <div class="modal picker">
    <h3>New zone set</h3>
    <div class="fields">
      <label>Kind
        <select bind:value={kind}>{#each KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}</select>
      </label>
      <label>Sport
        <select bind:value={sport}>
          <option value={null}>All sports</option>
          {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
        </select>
      </label>
    </div>

    <h4>Based on</h4>
    <div class="choices">
      {#each bases as b (b.basis)}
        <label class:off={b.missing.length > 0} title={b.missing.length ? `Add ${b.missing.join(" and ")} first` : ""}>
          <input type="radio" name="basis" value={b.basis} bind:group={basis} disabled={b.missing.length > 0} />
          {b.basis}
          {#if b.missing.length}<span class="muted">· needs {b.missing.join(", ")}</span>{/if}
        </label>
      {/each}
    </div>

    <h4>System</h4>
    <div class="choices">
      {#each systems as t (t.id)}
        <label>
          <input type="radio" name="system" value={t.id} bind:group={chosen} />
          {t.system}{t.sport ? ` · ${SPORT_LABELS[t.sport]}` : ""} <span class="muted">· {t.names.length} zones · {t.reference}</span>
        </label>
      {/each}
    </div>

    {#if template}
      <table>
        <thead><tr><th>Zone</th><th>Starts at</th><th class="num">Today ({kindUnit(kind, units, pace)})</th></tr></thead>
        <tbody>
          {#each template.names as name, i (i)}
            {@const value = boundValue(template.bounds[i], where)}
            <tr>
              <td>{name}</td>
              <td class="muted">{boundText(template.bounds[i], kind, units, pace)}</td>
              <td class="num">{value === null ? "–" : valueText(kind, value, units, pace) || "–"}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if missing(template).length}<p class="muted">Add {missing(template).join(" and ")} to see every value.</p>{/if}
    {/if}

    <div class="row actions">
      <span class="grow"></span>
      <button onclick={oncancel}>Cancel</button>
      <button class="primary" disabled={!template} onclick={() => template && onpick(template, sport)}>Start from these zones</button>
    </div>
  </div>
</div>

<style>
  .picker {
    width: min(720px, 92vw);
  }
  .fields {
    display: grid;
    gap: 6px;
  }
  .fields label {
    display: grid;
    grid-template-columns: 120px 1fr;
    gap: 8px;
    align-items: center;
  }
  h4 {
    margin: 12px 0 4px;
  }
  .choices {
    display: grid;
    gap: 2px;
  }
  .choices label.off {
    opacity: 0.55;
  }
  table {
    margin-top: 10px;
  }
  .actions {
    margin-top: 12px;
  }
</style>
