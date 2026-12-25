<script lang="ts">
  // Importing a page someone exported: check it, list what it adds, then
  // install it. A page with chart scripts brings JavaScript, which is shown
  // for review before it can be imported.
  import { api } from "../../api/client";
  import type { BundlePreview } from "../../api/client";
  import { pickFile } from "../../lib/dialog";
  import { escapeClose } from "../../lib/escape";
  import { bumpData } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";
  import ScriptReview, { changeLabel } from "./ScriptReview.svelte";

  const feedback = new Feedback();
  let bundle = $state<{ path: string; preview: BundlePreview } | null>(null);
  let reviewing = $state(false);
  let reviewed = $state(false);

  async function choose() {
    const path = await pickFile("Harrier page", ["harrierpage", "json"]);
    if (!path) return;
    await feedback.run(async () => {
      bundle = { path, preview: await api.pagesImportPreview(path) };
      reviewed = false;
    });
  }

  function install() {
    feedback.run(async () => {
      await api.pagesImport(bundle!.path);
      bundle = null;
      bumpData();
    }, "Page imported.");
  }

  function closeReview() {
    reviewing = false;
    reviewed = true;
  }
</script>

<div class="row"><h3 class="grow">Pages</h3><button onclick={choose}>Import page…</button></div>
<p class="muted">
  Export a page from its page bar. Importing checks it and lists what it adds before installing anything; a page with chart scripts
  shows you their code first.
</p>
<FeedbackLine {feedback} />

{#if bundle}
  {@const p = bundle.preview}
  {@const code = p.files.length > 0}
  <div class="modal-backdrop" use:escapeClose={() => (bundle = null)}>
    <div class="modal">
      <h3>Import “{p.name}”?</h3>
      <p>A page for the {p.tab} tab with {p.tiles} tiles.</p>
      {#if p.new_metrics.length}<p>Adds custom metrics: {p.new_metrics.join(", ")}</p>{/if}
      {#if p.replaced_metrics.length}<p class="error">Replaces custom metrics: {p.replaced_metrics.join(", ")}</p>{/if}
      {#if p.missing_plugins.length}<p class="error">Needs plugins that are not installed: {p.missing_plugins.join(", ")}</p>{/if}
      {#if code}
        <div class="code-warning">
          <p>
            <strong>This page includes JavaScript.</strong> Its charts are scripts, and importing it adds {p.files.length}
            {p.files.length === 1 ? "file" : "files"} to your chart scripts folder:
          </p>
          <ul>
            {#each p.files as f (f.path)}
              <li><code>{f.path}</code> <span class:error={f.change === "changes"} class:muted={f.change !== "changes"}>({changeLabel(f)})</span></li>
            {/each}
          </ul>
          <button onclick={() => (reviewing = true)}>Review code…</button>
          {#if !reviewed}<span class="muted">Review the code to import the page.</span>{/if}
        </div>
      {/if}
      <div class="row">
        <span class="grow"></span>
        <button onclick={() => (bundle = null)}>Cancel</button>
        <button class="primary" onclick={install} disabled={code && !reviewed}>Import</button>
      </div>
    </div>
  </div>
  {#if reviewing}
    <ScriptReview files={p.files} onclose={closeReview} />
  {/if}
{/if}

<style>
  .code-warning {
    border: 1px solid var(--danger);
    border-radius: 8px;
    padding: 8px 12px;
    margin-bottom: 12px;
  }
  .code-warning ul {
    margin: 4px 0 8px;
    padding-left: 20px;
  }
</style>
