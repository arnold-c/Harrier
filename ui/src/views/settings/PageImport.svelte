<script lang="ts">
  // Importing a page someone exported: check it, list what it adds, then
  // install it.
  import { api } from "../../api/client";
  import type { BundlePreview } from "../../api/client";
  import { pickFile } from "../../lib/dialog";
  import { escapeClose } from "../../lib/escape";
  import { bumpData } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let bundle = $state<{ path: string; preview: BundlePreview } | null>(null);

  async function choose() {
    const path = await pickFile("Harrier page", ["harrierpage", "json"]);
    if (path) await feedback.run(async () => (bundle = { path, preview: await api.pagesImportPreview(path) }));
  }

  function install() {
    feedback.run(async () => {
      await api.pagesImport(bundle!.path);
      bundle = null;
      bumpData();
    }, "Page imported.");
  }
</script>

<div class="row"><h3 class="grow">Pages</h3><button onclick={choose}>Import page…</button></div>
<p class="muted">Export a page from its page bar. Importing checks it and lists what it adds before installing anything.</p>
<FeedbackLine {feedback} />

{#if bundle}
  {@const p = bundle.preview}
  <div class="modal-backdrop" use:escapeClose={() => (bundle = null)}>
    <div class="modal">
      <h3>Import “{p.name}”?</h3>
      <p>A page for the {p.tab} tab with {p.tiles} tiles.</p>
      {#if p.new_metrics.length}<p>Adds custom metrics: {p.new_metrics.join(", ")}</p>{/if}
      {#if p.replaced_metrics.length}<p class="error">Replaces custom metrics: {p.replaced_metrics.join(", ")}</p>{/if}
      {#if p.missing_plugins.length}<p class="error">Needs plugins that are not installed: {p.missing_plugins.join(", ")}</p>{/if}
      <div class="row">
        <span class="grow"></span>
        <button onclick={() => (bundle = null)}>Cancel</button>
        <button class="primary" onclick={install}>Import</button>
      </div>
    </div>
  </div>
{/if}
