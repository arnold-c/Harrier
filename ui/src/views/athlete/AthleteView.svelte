<script lang="ts">
  // Athlete tab: profile header plus four GridStack tiles (Body metrics,
  // Weight trend, Thresholds, Zones) that can be moved and resized like
  // the main dashboard pages and persisted in settings.
  import { onDestroy, onMount } from "svelte";
  import { GridStack } from "gridstack";
  import "gridstack/dist/gridstack.min.css";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Athlete, BodyMetric, Value } from "../../api/client";
  import { onActions } from "../../app/actions";
  import { athleteFocus, athleteSettingsOpen, bodyImportOpen } from "../../app/athlete";
  import { askConfirm } from "../../lib/ask";
  import {
    ATHLETE_LAYOUT_SETTING,
    ATHLETE_TILE_LABELS,
    applyAthleteTileMoves,
    cloneAthleteLayout,
    isDefaultAthleteLayout,
    normalizeAthleteLayout,
    type AthleteTileId,
    type AthleteTileRect,
  } from "../../lib/athlete-layout";
  import { heightText, isoDate, toKg, weight } from "../../lib/format";
  import { makeContext } from "../../layout/context";
  import { COLUMNS, fillSpace, pageRows, type Rect } from "../../layout/page";
  import Tile from "../../layout/Tile.svelte";
  import { bumpData, dataVersion, rolling, units } from "../../state/context";
  import AthleteSwitcher from "./AthleteSwitcher.svelte";
  import Thresholds from "./Thresholds.svelte";
  import ZoneSets from "./ZoneSets.svelte";

  const BASE_CELL = 56;

  let athlete = $state<Athlete | null>(null);
  let recent = $state<BodyMetric[]>([]);
  let weightText = $state("");
  let weightDate = $state(isoDate(new Date()));
  let error = $state<string | null>(null);
  let thresholdsPanel = $state<HTMLElement>();
  let flash = $state(false);

  let savedLayout = $state<AthleteTileRect[]>(cloneAthleteLayout());
  let layout = $state<AthleteTileRect[]>(cloneAthleteLayout());
  let editing = $state(false);
  let dirty = $state(false);
  let layoutVersion = $state(0);
  let gridEl: HTMLDivElement | undefined = $state();
  let grid: GridStack | null = null;

  const isCustomLayout = $derived(!isDefaultAthleteLayout(layout));

  // Brought here by Athlete → Edit Thresholds…; zone focus is ZoneSets'.
  $effect(() => {
    if ($athleteFocus?.section !== "thresholds" || !thresholdsPanel) return;
    athleteFocus.set(null);
    thresholdsPanel.scrollIntoView({ behavior: "smooth", block: "start" });
    flash = true;
    setTimeout(() => (flash = false), 1200);
  });

  $effect(() => {
    void $dataVersion;
    if (!inTauri()) return;
    api.athleteGet().then((a) => (athlete = a));
    api.bodyMetricsList([], rolling("3m").range.from, null).then((m) => (recent = m.reverse()));
  });

  onMount(() => {
    if (inTauri()) {
      api
        .settingsGet(ATHLETE_LAYOUT_SETTING)
        .then((raw) => {
          const loaded = normalizeAthleteLayout(raw);
          savedLayout = cloneAthleteLayout(loaded);
          layout = cloneAthleteLayout(loaded);
          layoutVersion += 1;
        })
        .catch(() => {});
    }
    return onActions({
      "page-edit": () => void toggleEditing(),
      "page-save": () => editing && dirty && void saveLayout(),
      "page-cancel": () => editing && cancelEdit(),
      "page-reset": () => editing && void resetLayout(),
    });
  });

  /** Sets GridStack's gs-* attributes on each tile node. */
  function gs(node: HTMLElement, t: AthleteTileRect) {
    const apply = (r: AthleteTileRect) => {
      node.setAttribute("gs-id", r.id);
      node.setAttribute("gs-x", String(r.x));
      node.setAttribute("gs-y", String(r.y));
      node.setAttribute("gs-w", String(r.w));
      node.setAttribute("gs-h", String(r.h));
      node.setAttribute("gs-min-w", "2");
      node.setAttribute("gs-min-h", "2");
    };
    apply(t);
    return { update: apply };
  }

  // Re-initialise GridStack when edit mode or loaded/reset layout version changes.
  $effect(() => {
    const edit = editing;
    void layoutVersion;
    if (!gridEl) return;
    queueMicrotask(() => {
      grid?.destroy(false);
      grid = GridStack.init(
        {
          column: COLUMNS,
          cellHeight: BASE_CELL,
          margin: 4,
          staticGrid: !edit,
          animate: false,
          mode: "float",
          resizable: { handles: "n,ne,e,se,s,sw,w,nw" },
        },
        gridEl!,
      );
      grid?.on("change", (_e, items) => {
        layout = applyAthleteTileMoves(
          layout,
          items.map((i) => ({ id: String(i.id), x: i.x ?? 0, y: i.y ?? 0, w: i.w ?? 2, h: i.h ?? 2 })),
        );
        dirty = true;
      });
    });
  });

  onDestroy(() => grid?.destroy(false));

  const beforeFill = new Map<AthleteTileId, Rect>();
  const sameRect = (a: Rect, b: Rect) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

  function toggleFill(id: AthleteTileId, e: MouseEvent) {
    if (!grid || !gridEl || (e.target as HTMLElement).closest("button")) return;
    const tile = layout.find((t) => t.id === id);
    const filled = fillSpace(layout, id, pageRows(layout));
    if (!tile || !filled) return;
    const now: Rect = { x: tile.x, y: tile.y, w: tile.w, h: tile.h };
    const before = beforeFill.get(id);
    let next: Rect;
    if (!sameRect(filled, now)) {
      beforeFill.set(id, now);
      next = filled;
    } else if (before) {
      beforeFill.delete(id);
      next = before;
    } else return;
    const el = gridEl.querySelector<HTMLElement>(`.grid-stack-item[gs-id="${CSS.escape(id)}"]`);
    if (el) grid.update(el, next);
  }

  async function saveLayout() {
    try {
      const snapshot = cloneAthleteLayout(layout);
      if (inTauri()) {
        await api.settingsSet(ATHLETE_LAYOUT_SETTING, snapshot as unknown as Value);
      }
      savedLayout = cloneAthleteLayout(snapshot);
      dirty = false;
      editing = false;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function cancelEdit() {
    layout = cloneAthleteLayout(savedLayout);
    dirty = false;
    editing = false;
    layoutVersion += 1;
  }

  async function toggleEditing() {
    if (!editing) {
      editing = true;
    } else if (!dirty || (await askConfirm("Discard changes to the Athlete layout?", { action: "Discard", danger: true }))) {
      cancelEdit();
    }
  }

  async function resetLayout() {
    if (!(await askConfirm("Reset the Athlete page to the default layout?", { action: "Reset", danger: true }))) return;
    layout = cloneAthleteLayout();
    dirty = !isDefaultAthleteLayout(savedLayout);
    layoutVersion += 1;
    if (!editing) {
      await saveLayout();
    }
  }

  /** The profile in one line, such as "Female · born 1990 · 170 cm". */
  const details = $derived.by(() => {
    if (!athlete) return "";
    const height = heightText(athlete.height_cm, $units);
    return [
      athlete.sex ? athlete.sex.charAt(0).toUpperCase() + athlete.sex.slice(1) : null,
      athlete.birth_year ? `born ${athlete.birth_year}` : null,
      height ? `${height}${$units === "metric" ? " cm" : ""}` : null,
      athlete.default_weight_kg ? `default weight ${weight(athlete.default_weight_kg, $units)}` : null,
    ]
      .filter(Boolean)
      .join(" · ");
  });

  async function addWeight() {
    const v = Number(weightText.replace(",", "."));
    if (!Number.isFinite(v) || v <= 0) return;
    try {
      await api.bodyMetricsUpsert({ id: null, date: weightDate, time: null, kind: "weight", value: toKg(v, $units), unit: "kg", source: "manual" });
      weightText = "";
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function remove(m: BodyMetric) {
    if (m.id) {
      await api.bodyMetricsDelete(m.id);
      bumpData();
    }
  }

  const trendTile = { id: "weight", x: 0, y: 0, w: 12, h: 5, chart: "weight-trend", config: { kind: "weight", smoothing_days: 7 } };
  const trendCtx = $derived(makeContext({ activity: null, range: rolling("12m").range, season: null }));
</script>

<div class="athlete">
  {#if error}<p class="error">{error}</p>{/if}
  <section class="panel athletes">
    <AthleteSwitcher />
  </section>
  <section class="panel row profile">
    <h2>{athlete?.name ?? ""}</h2>
    <span class="muted grow">{details || "Add sex, birth year and height in the athlete settings."}</span>
    {#if editing}
      {#if isCustomLayout}
        <button type="button" class="danger" onclick={resetLayout}>Reset layout</button>
      {/if}
      <button type="button" onclick={cancelEdit}>Cancel</button>
      <button type="button" class="primary" onclick={saveLayout} disabled={!dirty}>Save</button>
    {:else}
      <button type="button" onclick={() => (editing = true)} title="Move and resize tiles on this page">Edit layout</button>
    {/if}
    <button type="button" onclick={() => athleteSettingsOpen.set(true)}>Athlete settings…</button>
  </section>

  <div class="grid-wrap">
    <div class="grid-stack" class:editing bind:this={gridEl}>
      {#each layout as t (t.id)}
        <div class="grid-stack-item" use:gs={t}>
          <div class="grid-stack-item-content panel" class:flash={t.id === "thresholds" && flash}>
            {#if editing}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                class="tile-bar row"
                ondblclick={(e) => toggleFill(t.id, e)}
                title="Drag to move · Resize from any edge · Double-click to fill free space"
              >
                <span class="grow">{ATHLETE_TILE_LABELS[t.id]}</span>
              </div>
            {/if}
            {#if t.id === "body_metrics"}
              <div class="tile-inner padded" class:with-bar={editing}>
                <div class="row"><h3 class="grow">Body metrics</h3><button type="button" onclick={() => bodyImportOpen.set(true)}>Import CSV…</button></div>
                <div class="row weight-entry">
                  <input type="date" bind:value={weightDate} />
                  <input placeholder={`Weight (${$units === "imperial" ? "lb" : "kg"})`} bind:value={weightText} inputmode="decimal" onkeydown={(e) => e.key === "Enter" && addWeight()} />
                  <button type="button" class="primary" onclick={addWeight}>Add</button>
                </div>
                <div class="scroll">
                  <table>
                    <tbody>
                      {#each recent as m (m.id)}
                        <tr>
                          <td>{m.date}</td>
                          <td>{m.kind.replace("_", " ")}</td>
                          <td class="num">{m.kind === "weight" ? weight(m.value, $units) : `${m.value} ${m.unit}`}</td>
                          <td class="muted">{m.source}</td>
                          <td><button type="button" class="danger" onclick={() => remove(m)}>✕</button></td>
                        </tr>
                      {:else}
                        <tr><td class="muted">No entries in the last three months.</td></tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              </div>
            {:else if t.id === "weight_trend"}
              <div class="tile-inner chart-inner" class:with-bar={editing}>
                {#key $dataVersion + $units}
                  <Tile tile={trendTile} ctx={trendCtx} version={$dataVersion} />
                {/key}
              </div>
            {:else if t.id === "thresholds"}
              <div class="tile-inner flex-tile" class:with-bar={editing} bind:this={thresholdsPanel}>
                <Thresholds />
              </div>
            {:else if t.id === "zones"}
              <div class="tile-inner flex-tile" class:with-bar={editing}>
                <ZoneSets />
              </div>
            {/if}
          </div>
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .athlete {
    padding: 8px;
    height: 100%;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .athletes {
    flex: none;
    padding: 6px 12px;
  }
  .profile {
    flex: none;
    padding: 8px 12px;
    gap: 8px;
    align-items: center;
  }
  .profile h2 {
    margin: 0;
    font-size: calc(16px * var(--font-scale, 1));
  }
  .grid-wrap {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .grid-stack-item-content {
    overflow: hidden;
  }
  .tile-bar {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    height: 26px;
    padding: 2px 8px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--border);
    cursor: move;
    z-index: 2;
    font-size: calc(12px * var(--font-scale, 1));
    font-weight: 600;
  }
  .tile-inner {
    position: absolute;
    inset: 0;
    overflow: auto;
  }
  .tile-inner.with-bar {
    top: 26px;
  }
  .tile-inner.padded {
    padding: 8px 12px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .tile-inner.flex-tile {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .tile-inner.chart-inner {
    overflow: hidden;
  }
  .grid-stack.editing :global(.grid-stack-item-content) {
    outline: 1px dashed var(--accent);
  }
  h3 {
    margin: 4px 0 8px;
  }
  .weight-entry {
    gap: 6px;
    flex-wrap: wrap;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    margin-top: 6px;
  }
  .flash {
    outline: 2px solid var(--accent);
    transition: outline-color 0.6s;
  }
</style>
