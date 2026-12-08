<script lang="ts">
  // Settings: units, calendar, library location, backups, auto-import,
  // merging, map tiles, page import, custom metrics, chart scripts, plugins
  // and keyboard shortcuts.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { BundlePreview } from "../../api/client";
  import { exportLibraryDialog } from "../../app/library";
  import { askConfirm } from "../../lib/ask";
  import { pickFile, pickFolder } from "../../lib/dialog";
  import { bumpData, units } from "../../state/context";
  import { FONT_STEPS, ZOOM_STEPS, fontScale, setFontScale, setUnits, setZoom, zoom } from "../../lib/display";
  import AutoImportSettings from "./AutoImportSettings.svelte";
  import ChartScripts from "./ChartScripts.svelte";
  import CustomMetrics from "./CustomMetrics.svelte";
  import Keybindings from "./Keybindings.svelte";
  import Plugins from "./Plugins.svelte";

  let weekStart = $state("mon");
  let location = $state("");
  let mapStyle = $state("");
  let mapKey = $state("");
  let mergeDeletes = $state(false);
  let message = $state<string | null>(null);
  let error = $state<string | null>(null);
  let bundle = $state<{ path: string; preview: BundlePreview } | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    const get = async (k: string) => await api.settingsGet(k);
    weekStart = ((await get("week_start")) as string) ?? "mon";
    mapStyle = ((await get("map_style_url")) as string) ?? "";
    mapKey = ((await get("map_api_key")) as string) ?? "";
    mergeDeletes = (await get("merge_delete_sources")) === true;
    location = await api.libraryLocation();
  });

  async function run(f: () => Promise<unknown>, ok?: string) {
    try {
      await f();
      error = null;
      if (ok) message = ok;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function moveLibrary() {
    const f = await pickFolder("Choose the library folder (an existing library or an empty folder)");
    if (f && (await askConfirm(`Switch to the library in ${f}? Harrier will restart.`, { action: "Switch" }))) await run(() => api.setLibraryLocation(f));
  }

  async function restore() {
    const f = await pickFolder("Choose a backup folder to restore");
    if (f && (await askConfirm("Replace the current library with this backup? Harrier will restart.", { action: "Restore", danger: true }))) await run(() => api.restoreLibrary(f));
  }

  async function importPage() {
    const path = await pickFile("Harrier page", ["harrierpage", "json"]);
    if (path) await run(async () => (bundle = { path, preview: await api.pagesImportPreview(path) }));
  }
</script>

<div class="settings">
  {#if error}<p class="error">{error}</p>{/if}
  {#if message}<p class="muted">{message}</p>{/if}

  <section class="panel">
    <h3>General</h3>
    <div class="form">
      <label>Units
        <select value={$units} onchange={(e) => run(() => setUnits((e.target as HTMLSelectElement).value as "metric" | "imperial"))}>
          <option value="metric">Metric</option>
          <option value="imperial">Imperial</option>
        </select>
      </label>
      <label>Zoom
        <select value={$zoom} onchange={(e) => setZoom(Number((e.target as HTMLSelectElement).value))} title="Scales everything. Its keyboard shortcuts are below">
          {#each ZOOM_STEPS as z (z)}<option value={z}>{Math.round(z * 100)}%</option>{/each}
        </select>
      </label>
      <label>Text size
        <select value={$fontScale} onchange={(e) => setFontScale(Number((e.target as HTMLSelectElement).value))} title="Scales text only. Its keyboard shortcuts are below">
          {#each FONT_STEPS as f (f)}<option value={f}>{Math.round(f * 100)}%</option>{/each}
        </select>
      </label>
      <label>Weeks start on
        <select bind:value={weekStart} onchange={() => run(() => api.settingsSet("week_start", weekStart), "Saved.")}>
          <option value="mon">Monday</option>
          <option value="sun">Sunday</option>
          <option value="sat">Saturday</option>
        </select>
      </label>
    </div>
  </section>

  <section class="panel">
    <h3>Library</h3>
    <div class="form">
      <label>Location <span class="row"><code class="grow">{location}</code><button onclick={moveLibrary}>Change…</button></span></label>
      <label>Metrics <span class="row"><button onclick={() => run(() => api.recomputeMetrics(), "Recomputing in the background.")}>Recompute stale metrics</button></span></label>
      <label>Backup
        <span class="row">
          <button onclick={exportLibraryDialog}>Export library…</button>
          <button onclick={restore}>Restore from backup…</button>
        </span>
      </label>
    </div>
  </section>

  <section class="panel"><AutoImportSettings /></section>

  <section class="panel">
    <h3>Merging</h3>
    <p class="muted">
      Merge activities from an activity's Merge… button or the import review. New activities from the review are always
      replaced by the merge; this sets what happens to activities already in the library (you can change it for each
      merge).
    </p>
    <div class="form">
      <label>Library activities merged
        <select
          value={mergeDeletes ? "delete" : "keep"}
          onchange={(e) => {
            mergeDeletes = (e.target as HTMLSelectElement).value === "delete";
            run(() => api.settingsSet("merge_delete_sources", mergeDeletes), "Saved.");
          }}
        >
          <option value="keep">Kept as copies for me to delete</option>
          <option value="delete">Deleted</option>
        </select>
      </label>
    </div>
  </section>

  <section class="panel">
    <h3>Maps</h3>
    <p class="muted">
      A MapLibre style URL from a hosted provider (MapTiler, Stadia, …) or a self-hosted PMTiles style, with its key. For
      Mapbox, use a style such as <code>mapbox://styles/mapbox/outdoors-v12</code> (or your own,
      <code>mapbox://styles/&lt;user&gt;/&lt;style&gt;</code>) and a public access token (<code>pk.…</code>); it is shown as
      raster tiles. Leave the URL empty for a plain background. Maps pick up changes when next opened.
    </p>
    <div class="form">
      <label>Style URL <input bind:value={mapStyle} onchange={() => run(() => api.settingsSet("map_style_url", mapStyle), "Saved.")} placeholder="https://…/style.json or mapbox://styles/mapbox/outdoors-v12" /></label>
      <label>API key / token <input bind:value={mapKey} onchange={() => run(() => api.settingsSet("map_api_key", mapKey), "Saved.")} placeholder="key, or a Mapbox pk.… token" /></label>
    </div>
  </section>

  <section class="panel">
    <div class="row"><h3 class="grow">Pages</h3><button onclick={importPage}>Import page…</button></div>
    <p class="muted">Export a page from its page bar. Importing checks it and lists what it adds before installing anything.</p>
  </section>

  <section class="panel"><CustomMetrics /></section>
  <section class="panel"><ChartScripts /></section>
  <section class="panel"><Plugins /></section>
  <section class="panel"><Keybindings /></section>
</div>

{#if bundle}
  {@const p = bundle.preview}
  <div class="modal-backdrop">
    <div class="modal">
      <h3>Import “{p.name}”?</h3>
      <p>A page for the {p.tab} tab with {p.tiles} tiles.</p>
      {#if p.new_metrics.length}<p>Adds custom metrics: {p.new_metrics.join(", ")}</p>{/if}
      {#if p.replaced_metrics.length}<p class="error">Replaces custom metrics: {p.replaced_metrics.join(", ")}</p>{/if}
      {#if p.missing_plugins.length}<p class="error">Needs plugins that are not installed: {p.missing_plugins.join(", ")}</p>{/if}
      <div class="row">
        <span class="grow"></span>
        <button onclick={() => (bundle = null)}>Cancel</button>
        <button
          class="primary"
          onclick={() =>
            run(async () => {
              await api.pagesImport(bundle!.path);
              bundle = null;
              bumpData();
            }, "Page imported.")}>Import</button
        >
      </div>
    </div>
  </div>
{/if}

<style>
  .settings {
    padding: 8px;
    height: 100%;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  section {
    padding: 8px 12px;
  }
  h3 {
    margin: 4px 0 8px;
  }
  .form {
    display: grid;
    gap: 8px;
  }
  .form label {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 8px;
    align-items: center;
  }
</style>
