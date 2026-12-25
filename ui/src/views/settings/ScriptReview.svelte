<script lang="ts" module>
  import type { BundledFilePreview, FileChange } from "../../api/client";

  /** What importing the file does, in a few words. */
  export function changeLabel(f: BundledFilePreview): string {
    const labels: Record<FileChange, string> = {
      new: "new",
      same: "unchanged",
      changes: f.path === "imports.json" ? "adds to your imports.json" : "replaces your file",
    };
    return labels[f.change];
  }
</script>

<script lang="ts">
  // The JavaScript a page bundle would add to the chart scripts folder,
  // file by file, to read before importing it.
  import { escapeClose } from "../../lib/escape";

  let { files, onclose }: { files: BundledFilePreview[]; onclose: () => void } = $props();

  let shown = $state(0);
  const file = $derived(files[shown]);
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal modal-centred review" role="dialog" aria-label="Review chart scripts">
    <h3>Review the code</h3>
    <p class="muted">
      These files go into your chart scripts folder. Charts run in a sandbox with no network, but they see the data Harrier gives
      them. Import only code you trust.
    </p>
    <div class="body">
      <ul class="files">
        {#each files as f, i (f.path)}
          <li>
            <button class:active={i === shown} onclick={() => (shown = i)}>
              <span class="path">{f.path}</span>
              <span class="change" class:error={f.change === "changes"}>{changeLabel(f)}</span>
            </button>
          </li>
        {/each}
      </ul>
      <pre class="source"><code>{file?.source}</code></pre>
    </div>
    <div class="row">
      <span class="grow"></span>
      <button class="primary" onclick={onclose}>Done</button>
    </div>
  </div>
</div>

<style>
  .review {
    width: min(1000px, 90vw);
    height: min(720px, calc(100vh - 2 * var(--modal-gap)));
    display: flex;
    flex-direction: column;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: 12px;
    margin-bottom: 12px;
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 0;
    width: 220px;
    flex: none;
    overflow: auto;
  }
  .files button {
    width: 100%;
    text-align: left;
    display: flex;
    flex-direction: column;
    background: none;
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 4px 8px;
  }
  .files button.active {
    border-color: var(--accent);
  }
  .path {
    font-family: var(--mono);
    word-break: break-all;
  }
  .change {
    font-size: 0.85em;
    color: var(--muted);
  }
  .change.error {
    color: var(--danger);
  }
  .source {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: auto;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    font-family: var(--mono);
    font-size: calc(12px * var(--font-scale, 1));
    white-space: pre;
  }
</style>
