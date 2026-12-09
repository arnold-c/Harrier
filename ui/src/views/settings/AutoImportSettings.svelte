<script lang="ts">
  // Auto-import: the watched folders, whether new files wait for review,
  // whether the folders are read for files added while Harrier was closed,
  // and the files it no longer offers.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { AutoImport, IgnoreReason, IgnoredFile } from "../../api/client";
  import { pickFolder } from "../../lib/dialog";
  import { scanOpen } from "../../app/review";

  const DEFAULTS: Required<AutoImport> = { enabled: false, folders: [], review: true, scan_on_start: true, scan_days: null };
  const REASONS: Record<IgnoreReason, string> = {
    skipped: "skipped for good",
    merged: "merged into another activity",
    deleted: "deleted after import",
    unreadable: "nothing Harrier can read",
  };

  let options = $state<Required<AutoImport>>({ ...DEFAULTS });
  let ignored = $state<IgnoredFile[]>([]);
  let showIgnored = $state(false);
  let error = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    try {
      options = { ...DEFAULTS, ...(await api.autoImportGet()) };
      ignored = await api.ignoredFilesList();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function save(change: Partial<AutoImport>) {
    const next = { ...options, ...change };
    try {
      await api.autoImportSet(next);
      options = next;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function addFolder() {
    const folder = await pickFolder("Folder to watch for new activity files");
    if (folder && !options.folders.includes(folder)) await save({ folders: [...options.folders, folder], enabled: true });
  }

  async function allow(file: IgnoredFile) {
    try {
      await api.ignoredFilesAllow(file.file_hash);
      ignored = ignored.filter((f) => f !== file);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const fileName = (path: string | null) => path?.split(/[\\/]/).pop() ?? "unknown file";
</script>

<h3>Auto-import</h3>
<p class="muted">
  Harrier watches these folders (and their subfolders) for new activity files. With review on, new files wait in a list
  where you accept, edit, merge or skip them; otherwise they are imported at once.
</p>
{#if error}<p class="error">{error}</p>{/if}
<div class="form">
  <label class="check">
    <input type="checkbox" checked={options.enabled} onchange={(e) => save({ enabled: (e.target as HTMLInputElement).checked })} />
    Watch folders for new files
  </label>
  <div class="folders">
    {#each options.folders as folder (folder)}
      <div class="row">
        <code class="grow">{folder}</code>
        <button onclick={() => save({ folders: options.folders.filter((f) => f !== folder) })}>Remove</button>
      </div>
    {:else}
      <p class="muted">No folders yet.</p>
    {/each}
    <div class="row">
      <button onclick={addFolder}>Add folder…</button>
      <button
        disabled={!options.enabled || options.folders.length === 0}
        onclick={() => scanOpen.set(true)}
        title="Read the folders now for files Harrier has not seen"
      >
        Scan now…
      </button>
    </div>
  </div>
  <label class="check" title="Off: new files are imported at once, and likely duplicates are reported">
    <input type="checkbox" checked={options.review} onchange={(e) => save({ review: (e.target as HTMLInputElement).checked })} />
    Review new files before importing them
  </label>
  <label class="check" title="Also reads the folders now, and whenever they change here">
    <input
      type="checkbox"
      checked={options.scan_on_start}
      onchange={(e) => save({ scan_on_start: (e.target as HTMLInputElement).checked })}
    />
    Look for files added while Harrier was closed
  </label>
  {#if options.scan_on_start}
    <label class="check indent" title="Files modified earlier are not read when looking, which keeps start-up quick with a large folder. Files that appear while Harrier runs are always read">
      Only files modified in the last
      <input
        class="days"
        type="number"
        min="1"
        step="1"
        placeholder="all"
        value={options.scan_days ?? ""}
        onchange={(e) => {
          const days = Math.round(Number((e.target as HTMLInputElement).value));
          save({ scan_days: days >= 1 ? days : null });
        }}
      />
      days (empty for all)
    </label>
  {/if}
  <div>
    <button onclick={() => (showIgnored = !showIgnored)}>
      {showIgnored ? "Hide" : "Show"} files not offered again ({ignored.length})
    </button>
  </div>
  {#if showIgnored}
    <ul class="ignored">
      {#each ignored as file (file.file_hash)}
        <li class="row">
          <span class="grow" title={file.path ?? file.file_hash}>{fileName(file.path)}</span>
          <span class="muted">{REASONS[file.reason]}</span>
          <button onclick={() => allow(file)} title="The auto-import offers it again when it next sees it">Offer again</button>
        </li>
      {:else}
        <li class="muted">None.</li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  h3 {
    margin: 4px 0 8px;
  }
  .form {
    display: grid;
    gap: 8px;
  }
  .check {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .indent {
    padding-left: 22px;
  }
  .days {
    width: 5em;
  }
  .folders {
    display: grid;
    gap: 4px;
    padding-left: 22px;
  }
  .folders p {
    margin: 0;
  }
  .ignored {
    list-style: none;
    margin: 0;
    padding: 0 0 0 22px;
    display: grid;
    gap: 4px;
    max-height: 240px;
    overflow: auto;
  }
</style>
