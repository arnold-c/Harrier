<script lang="ts">
  // Pages of a tab: page switcher, the tile grid, and the editor (add, move,
  // resize, configure and remove tiles; rename, save, reset, delete, export).
  // While editing, a tile resizes from any edge or corner with the opposite
  // edges pinned, and double-clicking its bar fills the free space around it
  // (again to restore it). Every change to the shown page can be undone and
  // redone (⌘Z, ⇧⌘Z), also after saving, until another page is shown.
  import { onDestroy, onMount } from "svelte";
  import type { Snippet } from "svelte";
  import { GridStack } from "gridstack";
  import "gridstack/dist/gridstack.min.css";
  import { api, errorMessage } from "../api/client";
  import type { Value, Page } from "../api/client";
  import { chartType, chartVersion, chartsFor } from "../charts/registry";
  import type { ChartContext } from "../charts/types";
  import { onActions } from "../app/actions";
  import { actionsFor, bindings } from "../app/actions";
  import { askConfirm, askText } from "../lib/ask";
  import { escapeClose } from "../lib/escape";
  import { chordOf, formatChord, isTextEntry } from "../lib/keys";
  import { canRedo, canUndo, record, redo, startHistory, undo } from "../lib/undo";
  import type { History } from "../lib/undo";
  import { createChartScript, openChartScript, renameChartScript, scriptName } from "../scripts/host";
  import { chartFiles } from "../scripts/modules";
  import { saveFile } from "../lib/dialog";
  import ConfigForm from "./ConfigForm.svelte";
  import Tile from "./Tile.svelte";
  import { COLUMNS, addTile, fillSpace, migratePage, moveTiles, pageRows, plain, removeTile, withDefaults } from "./page";
  import type { PageSpec, Rect, Tile as TileModel } from "./page";
  import { get } from "svelte/store";
  import { selectedPages } from "../state/context";
  import type { PageTab } from "../state/context";
  import { SPORT_LABELS, subSportLabel } from "../lib/format";
  import { activeScope, effectiveConfig, kindKey, setTileDefault, tileDefaults, tileKey } from "./tile-defaults";
  import type { ConfigScope } from "./tile-defaults";

  // `banner` shows under the page tabs, above the tiles, such as an
  // activity's route proposal.
  let { tab, ctx, version, banner }: { tab: PageTab; ctx: ChartContext; version: number; banner?: Snippet } = $props();

  let pages = $state<Page[]>([]);
  // Remember the page per tab, so changing activity, range, units or the
  // x axis keeps you on the page you were looking at.
  let selectedId = $state<string | null>(null);
  let spec = $state<PageSpec | null>(null);
  let editing = $state(false);
  /** The shown page's changes, to undo and redo; each value a plain copy. */
  let history = $state.raw<History<PageSpec> | null>(null);
  /** The shown page as last saved, as JSON. */
  let savedJson = $state("null");
  const dirty = $derived(JSON.stringify(spec) !== savedJson);
  /** Bumped when undo or redo moves tiles, so the grid reads their new places. */
  let layoutRev = $state(0);
  let rootEl: HTMLDivElement | undefined = $state();
  let configuring = $state<TileModel | null>(null);
  /** Whose settings the tile settings form edits; see tile-defaults.ts. */
  let configScope = $state<ConfigScope>("page");
  let picking = $state(false);
  let error = $state<string | null>(null);
  let gridEl: HTMLDivElement | undefined = $state();
  let wrapEl: HTMLDivElement | undefined = $state();
  let grid: GridStack | null = null;

  const page = $derived(pages.find((p) => p.id === selectedId) ?? null);

  function syncSelectedPage(id: string | null) {
    if (id) selectedPages.update((m) => (m[tab] === id ? m : { ...m, [tab]: id }));
  }

  // React to external page changes (e.g., Cmd+[/] back/forward history).
  $effect(() => {
    const storeId = $selectedPages[tab];
    if (storeId && storeId !== selectedId && pages.some((p) => p.id === storeId)) {
      selectedId = storeId;
      editing = false;
      open();
    }
  });

  /**
   * Row height. Activity and segment pages fit the space below the page
   * bar, so tiles keep their proportions whatever the window or header
   * size, down to a minimum row height; overview pages grow to fill short
   * pages but keep a larger minimum. Pages taller than the space scroll, so
   * a tile grown or moved far down is never out of reach. While editing,
   * rows stay tall enough to grab any tile by its bar.
   */
  const BASE_CELL = 56;
  const MIN_CELL = 12;
  const MIN_EDIT_CELL = 36;
  const fitsWindow = $derived(tab !== "overview");
  let cell = BASE_CELL;

  function fitHeight() {
    if (!grid || !wrapEl || !spec) return;
    const rows = pageRows(spec.tiles);
    if (rows === 0) return;
    const fitted = Math.floor((wrapEl.clientHeight - 2) / rows);
    const least = fitsWindow ? (editing ? MIN_EDIT_CELL : MIN_CELL) : BASE_CELL;
    const next = Math.max(least, fitted);
    if (next !== cell) {
      cell = next;
      grid.cellHeight(next);
    }
  }

  // Refit whenever the space for the grid changes (window, header, strip).
  $effect(() => {
    if (!wrapEl) return;
    const observer = new ResizeObserver(() => fitHeight());
    observer.observe(wrapEl);
    return () => observer.disconnect();
  });

  /** Lists the tab's pages and shows `select`; `keepHistory` after saving the shown page. */
  async function loadPages(select?: string, keepHistory = false) {
    try {
      pages = await api.pagesList(tab);
      const keep = select ?? selectedId ?? get(selectedPages)[tab];
      selectedId = pages.some((p) => p.id === keep) ? keep : (pages[0]?.id ?? null);
      syncSelectedPage(selectedId);
      open(keepHistory);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Shows the selected page as saved; its undo history starts afresh unless kept. */
  function open(keepHistory = false) {
    const p = pages.find((x) => x.id === selectedId);
    if (!keepHistory) {
      // Fill rectangles and the settings form belong to the page shown before.
      beforeFill.clear();
      configuring = null;
    }
    let shown: PageSpec | null = null;
    try {
      shown = p ? migratePage(p.spec) : null;
      error = null;
    } catch (e) {
      error = `This page cannot be shown: ${errorMessage(e)}`;
    }
    spec = shown;
    savedJson = JSON.stringify(shown);
    const now = shown ? plain(shown) : null;
    history = !now ? null : keepHistory && history ? { ...history, present: now } : startHistory(now);
  }

  /** Shows a change to the page, which can be undone. */
  function commit(next: PageSpec) {
    spec = next;
    const copy = plain(next);
    history = history ? record(history, copy) : startHistory(copy);
  }

  /** Undoes or redoes a change, editing the page to show it; false when there is none. */
  function step(move: typeof undo): boolean {
    if (!history) return false;
    const next = move(history);
    if (next === history) return false;
    history = next;
    spec = plain(next.present);
    const id = configuring?.id;
    if (id) configuring = spec.tiles.find((t) => t.id === id) ?? null;
    editing = true;
    layoutRev++;
    return true;
  }

  const UNDO = "Cmd+Z";
  const REDO = "Shift+Cmd+Z";

  /**
   * ⌘Z and ⇧⌘Z undo and redo page changes, except in text fields (which
   * undo their own typing), behind a dialog, or when bound to an action.
   */
  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || isTextEntry(e.target) || rootEl?.closest("[inert]")) return;
    const chord = chordOf(e);
    if ((chord !== UNDO && chord !== REDO) || actionsFor(get(bindings), chord).length > 0) return;
    if (step(chord === UNDO ? undo : redo)) e.preventDefault();
  }

  $effect(() => {
    void tab;
    loadPages();
  });

  /** Sets gridstack's gs-* attributes, which Svelte's typings do not know. */
  function gs(node: HTMLElement, t: TileModel) {
    const apply = (t: TileModel) => {
      node.setAttribute("gs-id", t.id);
      node.setAttribute("gs-x", String(t.x));
      node.setAttribute("gs-y", String(t.y));
      node.setAttribute("gs-w", String(t.w));
      node.setAttribute("gs-h", String(t.h));
    };
    apply(t);
    return { update: apply };
  }

  // Re-initialise the grid whenever the set of tiles or the edit mode
  // changes; gridstack picks up the rendered items. Tiles are told apart by
  // page as well as id, so another page's tile with the same id (built-in
  // pages share ids such as "map") is a different tile.
  $effect(() => {
    const key = spec?.tiles.map(keyOf).join(",");
    const edit = editing;
    void layoutRev;
    if (!gridEl || key === undefined) return;
    queueMicrotask(() => {
      grid?.destroy(false);
      grid = GridStack.init(
        {
          column: COLUMNS,
          cellHeight: cell > 0 ? cell : BASE_CELL,
          margin: 4,
          staticGrid: !edit,
          animate: false,
          // Tiles stay where they are put rather than floating up, so a
          // tile resized from its top edge keeps its bottom edge.
          mode: "float",
          resizable: { handles: "n,ne,e,se,s,sw,w,nw" },
        },
        gridEl!,
      );
      cell = -1;
      fitHeight();
      grid?.on("change", (_e, items) => {
        if (!spec) return;
        commit(
          moveTiles(
            spec,
            items.map((i) => ({ id: String(i.id), x: i.x ?? 0, y: i.y ?? 0, w: i.w ?? 1, h: i.h ?? 1 })),
          ),
        );
        // Moving a tile below the others adds rows; keep the page fitted.
        requestAnimationFrame(fitHeight);
      });
    });
  });

  onDestroy(() => grid?.destroy(false));

  /** Each filled tile of the shown page's rectangle before filling, so a second double-click restores it. */
  const beforeFill = new Map<string, Rect>();
  const sameRect = (a: Rect, b: Rect) => a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;

  function toggleFill(id: string, e: MouseEvent) {
    if (!spec || !grid || !gridEl || (e.target as HTMLElement).closest("button")) return;
    const tile = spec.tiles.find((t) => t.id === id);
    const filled = fillSpace(spec.tiles, id, pageRows(spec.tiles));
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
    // Reported back through the grid's change event, like a drag.
    if (el) grid.update(el, next);
  }

  async function save() {
    if (!spec || !page) return;
    try {
      const saved = await api.pagesSave(page.id, page.ord, spec as unknown as Value);
      editing = false;
      await loadPages(saved.id, true);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function newPage() {
    const name = await askText("Name of the new page", "My page");
    if (!name) return;
    const blank: PageSpec = { schema: 1, tab, name, tiles: [] };
    try {
      const saved = await api.pagesSave(null, null, blank as unknown as Value);
      await loadPages(saved.id);
      editing = true;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function resetOrDelete() {
    if (!page) return;
    const reset = page.base_id !== null;
    if (!(await askConfirm(reset ? "Reset this page to the built-in layout?" : `Delete the page “${page.name}”?`, { action: reset ? "Reset" : "Delete", danger: true }))) return;
    try {
      await api.pagesDelete(page.id);
      editing = false;
      await loadPages(page.base_id ?? undefined);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function exportPage() {
    if (!page) return;
    try {
      const target = await saveFile("Harrier page", ["harrierpage"], `${page.name}.harrierpage`);
      if (!target) return;
      // The bundle carries the page's chart scripts and what they import.
      const scripts = migratePage(page.spec)
        .tiles.map((t) => scriptName(t.chart))
        .filter((n): n is string => n !== null);
      const modules = await chartFiles(scripts, (path) => api.chartScriptsFile(path));
      await api.pagesExport(page.id, target.path, modules);
      await target.finish();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function cancel() {
    editing = false;
    open();
  }

  /** Whether unsaved changes may be dropped, asking if there are any. */
  async function mayDiscard(): Promise<boolean> {
    return !dirty || (await askConfirm("Discard changes to this page?", { action: "Discard", danger: true }));
  }

  async function choosePage(id: string) {
    if (!(await mayDiscard())) return;
    selectedId = id;
    syncSelectedPage(id);
    editing = false;
    open();
  }

  /** Shows another page; the shown one stays as it is. */
  function goTo(p: Page | undefined) {
    if (p && p.id !== selectedId) choosePage(p.id);
  }

  /** The page `by` places from the shown one, wrapping around. */
  function stepPage(by: number) {
    const i = pages.findIndex((p) => p.id === selectedId);
    goTo(pages[(i + by + pages.length) % pages.length]);
  }

  async function toggleEditing() {
    if (!editing) editing = !!spec;
    else if (await mayDiscard()) cancel();
  }

  /** Runs `f` in edit mode, entering it first. */
  function edit(f: () => void) {
    if (!spec) return;
    editing = true;
    f();
  }

  onMount(() =>
    onActions({
      "page-next": () => stepPage(1),
      "page-previous": () => stepPage(-1),
      ...Object.fromEntries([1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => [`page-${n}`, () => goTo(pages[n - 1])])),
      "page-edit": toggleEditing,
      "page-add-tile": () => edit(() => (picking = true)),
      "page-new-chart-script": () => edit(newScript),
      "page-save": () => editing && dirty && save(),
      "page-cancel": () => editing && cancel(),
      "page-new": newPage,
      "page-rename": () => edit(rename),
      "page-export": exportPage,
      "page-reset": () => page && (page.base_id || !page.builtin) && resetOrDelete(),
      "page-undo": () => step(undo),
      "page-redo": () => step(redo),
    }),
  );

  async function rename() {
    if (!spec) return;
    const name = await askText("Page name", spec.name);
    if (name) commit({ ...spec, name });
  }

  /** A tile's identity across pages: its page and id. Also its settings key. */
  const keyOf = (t: TileModel) => (page ? tileKey(page.id, page.base_id, t.id) : t.id);

  function configure(t: TileModel) {
    configScope = activeScope($tileDefaults, keyOf(t), ctx.activity);
    configuring = t;
  }

  /** Scopes the settings form offers: the page, and on activity pages the activity's sport and sub-sport. */
  const scopes = $derived.by(() => {
    const a = ctx.activity;
    const out: { scope: ConfigScope; label: string }[] = [{ scope: "page", label: "All activities" }];
    if (tab !== "activities" || !a) return out;
    out.push({ scope: "sport", label: `${SPORT_LABELS[a.sport]} only` });
    if (a.sub_sport) out.push({ scope: "sub_sport", label: `${SPORT_LABELS[a.sport]} · ${subSportLabel(a.sub_sport)} only` });
    return out;
  });

  /** The form's value for the chosen scope: its own settings, else what the tile shows now. */
  function scopedConfig(t: TileModel, scope: ConfigScope): Record<string, unknown> {
    const kind = ctx.activity ? kindKey(scope, ctx.activity) : null;
    if (!kind) return t.config;
    return $tileDefaults[kind]?.[keyOf(t)] ?? effectiveConfig($tileDefaults, keyOf(t), ctx.activity, t.config);
  }

  function changeConfig(t: TileModel, v: Record<string, unknown>) {
    const kind = ctx.activity ? kindKey(configScope, ctx.activity) : null;
    if (kind) setTileDefault(kind, keyOf(t), v).catch((e) => (error = errorMessage(e)));
    else updateTileConfig(t.id, v);
  }

  /** Writes a chart script from the template and adds a tile showing it. */
  async function newScript() {
    const title = await askText("Name of the new chart", "My chart");
    if (!title || !spec) return;
    try {
      const chart = chartType(await createChartScript(title));
      if (chart) commit(addTile(spec, chart));
      picking = false;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /**
   * Renames a tile's chart script. A copy changes this tile only; a move
   * changes every tile of this page (other pages were updated when saved).
   */
  async function renameScript(t: TileModel) {
    const name = scriptName(t.chart);
    if (!name || !spec) return;
    const title = await askText("New name of the chart", chartType(t.chart)?.name ?? name);
    if (!title) return;
    try {
      const r = await renameChartScript(name, title);
      commit({
        ...spec,
        tiles: spec.tiles.map((x) => (x.id === t.id || (r.moved && x.chart === r.from) ? { ...x, chart: r.to } : x)),
      });
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function updateTileConfig(id: string, config: Record<string, unknown>) {
    if (!spec) return;
    commit({ ...spec, tiles: spec.tiles.map((t) => (t.id === id ? { ...t, config } : t)) });
    if (configuring?.id === id) configuring = spec!.tiles.find((t) => t.id === id) ?? null;
  }

  /**
   * Keeps settings a chart chose for its own tile (`ctx.saveConfig`), where
   * its settings form would: for the activity's sport when the tile has
   * settings for it, else on the page, saved at once unless the page is
   * being edited.
   */
  async function keepTileConfig(t: TileModel, config: Record<string, unknown>) {
    const kind = ctx.activity ? kindKey(activeScope($tileDefaults, keyOf(t), ctx.activity), ctx.activity) : null;
    if (kind) return setTileDefault(kind, keyOf(t), config).catch((e) => (error = errorMessage(e)));
    updateTileConfig(t.id, config);
    if (editing || !spec || !page) return;
    try {
      const saved = await api.pagesSave(page.id, page.ord, spec as unknown as Value);
      await loadPages(saved.id, true);
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="pages" bind:this={rootEl}>
  <div class="bar row">
    {#each pages as p (p.id)}
      <button class:active={p.id === selectedId} onclick={() => choosePage(p.id)}>{p.name}</button>
    {/each}
    <button onclick={newPage} title="New page">＋</button>
    <span class="grow"></span>
    {#if editing}
      <button onclick={() => step(undo)} disabled={!history || !canUndo(history)} title={`Undo the last change to the page (${formatChord(UNDO)})`}>Undo</button>
      <button onclick={() => step(redo)} disabled={!history || !canRedo(history)} title={`Redo (${formatChord(REDO)})`}>Redo</button>
      <button onclick={() => (picking = true)}>Add tile</button>
      <button onclick={rename}>Rename</button>
      {#if page && (page.base_id || !page.builtin)}
        <button class="danger" onclick={resetOrDelete}>{page.base_id ? "Reset to default" : "Delete page"}</button>
      {/if}
      <button onclick={cancel}>Cancel</button>
      <button class="primary" onclick={save} disabled={!dirty}>Save</button>
    {:else}
      <button onclick={exportPage} disabled={!page}>Export</button>
      <button onclick={() => (editing = true)} disabled={!spec}>Edit page</button>
    {/if}
  </div>

  {@render banner?.()}

  {#if error}<p class="error">{error}</p>{/if}

  {#if spec}
    <div class="grid-wrap" bind:this={wrapEl}>
    {#key $chartVersion}
      <div class="grid-stack" class:editing bind:this={gridEl}>
        {#each spec.tiles as t (keyOf(t))}
          <div class="grid-stack-item" use:gs={t}>
            <div class="grid-stack-item-content panel">
              {#if editing}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div class="tile-bar row" ondblclick={(e) => toggleFill(t.id, e)} title="Drag to move; double-click to fill the space around it">
                  <span class="grow">{chartType(t.chart)?.name ?? t.chart}</span>
                  {#if scriptName(t.chart)}
                    <button onclick={() => openChartScript(scriptName(t.chart)!)} title="Edit the code in your editor">✎</button>
                    <button onclick={() => renameScript(t)} title="Rename the chart: a copy, or a move if set so in Settings">Aa</button>
                  {/if}
                  <button onclick={() => configure(t)} title="Settings">⚙</button>
                  <button
                    onclick={() => commit(removeTile(spec!, t.id))}
                    title="Remove">✕</button
                  >
                </div>
              {/if}
              <div class="tile-inner" class:with-bar={editing}>
                <Tile tile={t} {ctx} {version} settingsKey={keyOf(t)} onconfig={(c) => keepTileConfig(t, c)} />
              </div>
            </div>
          </div>
        {/each}
      </div>
    {/key}
    {#if spec.tiles.length === 0}
      <p class="muted">This page is empty. Choose “Edit page”, then “Add tile”.</p>
    {/if}
    </div>
  {/if}
</div>

{#if picking}
  <div class="modal-backdrop" use:escapeClose={() => (picking = false)}>
    <div class="modal">
      <div class="row">
        <h3 class="grow">Add a tile</h3>
        <button onclick={newScript} title="A chart you write in JavaScript and d3, in your own editor">New chart script…</button>
      </div>
      {#each chartsFor(tab) as c (c.id)}
        <div class="row pick">
          <span class="grow">{c.name} <span class="muted">{c.id}</span></span>
          <button
            onclick={() => {
              commit(addTile(spec!, c));
              picking = false;
            }}>Add</button
          >
        </div>
      {/each}
      <div class="row"><span class="grow"></span><button onclick={() => (picking = false)}>Close</button></div>
    </div>
  </div>
{/if}

{#if configuring}
  {@const chart = chartType(configuring.chart)}
  <div class="modal-backdrop" use:escapeClose={() => (configuring = null)}>
    <div class="modal">
      <h3>{chart?.name ?? configuring.chart}</h3>
      {#if scopes.length > 1}
        <div class="row scopes">
          <label>
            Settings for
            <select bind:value={configScope}>
              {#each scopes as s (s.scope)}<option value={s.scope}>{s.label}</option>{/each}
            </select>
          </label>
          {#if configScope !== "page"}
            {@const kind = ctx.activity ? kindKey(configScope, ctx.activity) : null}
            {#if kind && $tileDefaults[kind]?.[keyOf(configuring)]}
              <button onclick={() => setTileDefault(kind, keyOf(configuring!), null)}>Use the page's settings</button>
            {:else}
              <span class="muted">Uses the page's settings until changed.</span>
            {/if}
          {/if}
        </div>
      {/if}
      {#if chart}
        <ConfigForm
          schema={chart.configSchema}
          value={withDefaults<Record<string, unknown>>(chart, scopedConfig(configuring, configScope))}
          onchange={(v) => changeConfig(configuring!, v)}
          {ctx}
        />
      {/if}
      <div class="row" style="margin-top: 12px"><span class="grow"></span><button onclick={() => (configuring = null)}>Done</button></div>
    </div>
  </div>
{/if}

<style>
  .pages {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex: 1;
    min-height: 0;
  }
  .grid-wrap {
    flex: 1;
    min-height: 0;
    overflow-x: hidden;
    overflow-y: auto;
  }
  .bar button {
    border-color: transparent;
  }
  .bar button.active {
    border-color: var(--border);
    background: var(--panel);
    font-weight: 600;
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
    padding: 2px 6px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--border);
    cursor: move;
    z-index: 2;
  }
  .tile-bar button {
    padding: 0 6px;
  }
  .tile-inner {
    position: absolute;
    inset: 0;
  }
  .tile-inner.with-bar {
    top: 26px;
  }
  .grid-stack.editing :global(.grid-stack-item-content) {
    outline: 1px dashed var(--accent);
  }
  .pick {
    padding: 4px 0;
  }
  .scopes {
    margin-bottom: 10px;
  }
</style>
