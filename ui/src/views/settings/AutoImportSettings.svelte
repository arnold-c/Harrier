<script lang="ts">
  // Auto-import: the watched folders, whether new files wait for review,
  // whether the folders are read for files added while Harrier was closed,
  // and the files it no longer offers, which can be reviewed again.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { AutoImport, IgnoreReason, IgnoredFile } from "../../api/client";
  import { loadStaged } from "../../app/review";
  import { askConfirm, notify } from "../../lib/ask";
  import { chooseLocation } from "../../lib/dialog";
  import { describeVerdict } from "../../lib/matching";

  const DEFAULTS: Required<AutoImport> = {
    enabled: false,
    folders: [],
    review: true,
    scan_on_start: true,
    scan_days: null,
    leave_originals: false,
  };
  const REASONS: Record<IgnoreReason, string> = {
    skipped: "skipped for good",
    merged: "merged into another activity",
    deleted: "deleted after import",
    unreadable: "nothing Harrier can read",
    matched: "stacked onto a library activity",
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
    const folder = await chooseLocation("folder", "Folder to watch for new activity files");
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

  /** Puts the file in the review list now, without stacking it onto a match. */
  async function review(file: IgnoredFile) {
    try {
      await api.ignoredFilesReview(file.file_hash);
      ignored = ignored.filter((f) => f !== file);
      await loadStaged();
      notify(`${fileName(file.path)} is waiting in the review list.`);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const megabytes = (bytes: number) => `${(bytes / 1e6).toFixed(1)} MB`;

  async function removeCopies() {
    try {
      const found = await api.originalsRedundant(false);
      if (found.files === 0) {
        notify("No library copies of files in the watched folders.");
        return;
      }
      const ask =
        `Remove the library's copies of ${found.files} ${found.files === 1 ? "file" : "files"} (${megabytes(found.bytes)}) that are ` +
        "also in the watched folders? Their activities then re-read the files where they are; if you delete or edit a file " +
        "there, its activity keeps its data but can no longer be re-read.";
      if (!(await askConfirm(ask, { action: "Remove copies", danger: true }))) return;
      const removed = await api.originalsRedundant(true);
      notify(`Removed ${removed.files} ${removed.files === 1 ? "copy" : "copies"} (${megabytes(removed.bytes)}).`);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const fileName = (path: string | null) => path?.split(/[\\/]/).pop() ?? "unknown file";
</script>

<h3>Auto-import</h3>
<p class="muted">
  Harrier watches these folders (and their subfolders) for new activity files. With review on, new files wait in a list
  where you accept, edit, merge or skip them; otherwise they are imported at once. File → Scan Watched Folders… reads
  them on demand.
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
    <div class="row"><button onclick={addFolder}>Add folder…</button></div>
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
  <label class="check" title="Off: each file is copied into the library, so it can be re-read even after you delete it">
    <input
      type="checkbox"
      checked={options.leave_originals}
      onchange={(e) => save({ leave_originals: (e.target as HTMLInputElement).checked })}
    />
    Leave files in the watched folders instead of copying them into the library
  </label>
  {#if options.leave_originals}
    <div class="indent note">
      <p class="muted">
        Activities keep all their data either way. A file left in place is only needed to re-read it when Harrier learns
        to read more from files; if you delete or edit it, that cannot happen. Files moved within the watched folders are
        found again by the next scan, and backups copy in the files still there. Files imported by hand are always copied.
      </p>
      <button onclick={removeCopies} title="For files imported earlier, with copies">Remove library copies of files in the watched folders…</button>
    </div>
  {/if}
  <div>
    <button onclick={() => (showIgnored = !showIgnored)}>
      {showIgnored ? "Hide" : "Show"} files not offered again ({ignored.length})
    </button>
  </div>
  {#if showIgnored}
    <ul class="ignored">
      {#each ignored as file (file.file_hash)}
        <li>
          <div class="row">
            <span class="grow" title={file.path ?? file.file_hash}>{fileName(file.path)}</span>
            <span class="muted">{REASONS[file.reason]}</span>
            {#if file.reason !== "unreadable"}
              <button
                onclick={() => review(file)}
                title="Put it in the review list now, to compare, merge, accept or skip it yourself"
              >Review</button>
            {/if}
            <button onclick={() => allow(file)} title="The auto-import offers it again when it next sees it">Offer again</button>
          </div>
          {#if file.matched}
            <div class="muted verdict">{describeVerdict(file.matched)}</div>
          {/if}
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
  .note {
    display: grid;
    gap: 4px;
    justify-items: start;
  }
  .note p {
    margin: 0;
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
  .verdict {
    font-size: 0.9em;
    padding-left: 8px;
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
