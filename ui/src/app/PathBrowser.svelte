<script lang="ts">
  // Chooses a folder or file on the server's computer by looking through
  // its folders, for settings that keep a path there (watched folders,
  // the food tracker's database, the backup folder…). Starts where the
  // path set now is, else at the home folder, or for the backup folder on
  // a server with backup roots, at those. A folder's path can be typed
  // too, such as a new folder's; the setting checks it when it is set.
  import { onMount, untrack } from "svelte";
  import { api, errorMessage } from "../api/client";
  import type { PathChoices } from "../api/client";
  import type { PathRequest } from "../lib/ask";
  import { escapeClose } from "../lib/escape";
  import { baseName, joinPath, parentOf } from "../lib/paths";

  let { request, onchoose, onclose }: { request: PathRequest; onchoose: (path: string) => void; onclose: () => void } = $props();

  /** One dialog per request: `Dialogs.svelte` makes a new one for the next. */
  const req = untrack(() => request);
  const wantsFile = req.kind !== "folder";
  const extensions = (req.extensions ?? []).map((e) => `.${e}`).join(", ");
  let choices = $state<PathChoices | null>(null);
  /** The folder shown, or typed to be shown or chosen. */
  let typed = $state("");
  /** The existing file chosen. */
  let selected = $state<string | null>(req.kind === "file" ? (req.current ?? null) : null);
  /** The new file's name. */
  let name = $state(req.kind === "new file" ? baseName(req.current) || (req.name ?? "") : "");
  let error = $state<string | null>(null);

  /** Where Up goes: the folder above, or from an allowed folder, the list of them. */
  const up = $derived(choices?.parent ?? (choices?.restricted && choices.folder !== null ? null : undefined));

  const chosen = $derived.by(() => {
    if (req.kind === "file") return selected;
    const folder = typed.trim();
    if (req.kind === "folder") return folder || null;
    return folder && name.trim() ? joinPath(folder, name.trim()) : null;
  });

  function list(folder: string | null): Promise<PathChoices> {
    if (req.backup) return api.backupFolderChoices(folder);
    return api.pathChoices(folder, wantsFile ? (req.extensions ?? []) : null);
  }

  async function open(folder: string | null) {
    try {
      choices = await list(folder);
      typed = choices.folder ?? "";
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(async () => {
    const current = req.current ?? null;
    const start = current && wantsFile ? parentOf(current) : current;
    await open(start);
    if (error && start !== null) await open(null);
  });

  function pick(file: string) {
    if (req.kind === "file") selected = file;
    else name = baseName(file);
  }

  function choose() {
    if (chosen) onchoose(chosen);
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal" role="dialog" aria-modal="true" aria-label={req.title}>
    <h3>{req.title}</h3>
    <p class="muted">
      {#if choices?.restricted}Folders on the server's computer that its backup roots allow.
      {:else if req.kind === "folder"}Folders on the server's computer: open one and choose it, or type its path.
      {:else if req.kind === "file"}Files on the server's computer{extensions ? ` (${extensions})` : ""}.
      {:else}Choose the folder on the server's computer, then name the file.{/if}
    </p>
    {#if error}<p class="error">{error}</p>{/if}
    {#if choices}
      <div class="row path">
        <button onclick={() => open(up ?? null)} disabled={up === undefined} title="The folder above">↑</button>
        <input
          class="grow"
          bind:value={typed}
          aria-label="Folder"
          placeholder={choices.folder === null ? "Allowed folders: open one, or type a path in one" : ""}
          onkeydown={(e) => e.key === "Enter" && open(typed.trim() || null)}
          title="Press Return to list this folder"
        />
      </div>
      <ul class="entries">
        {#each choices.folders as folder (folder)}
          <li><button class="folder" onclick={() => open(folder)} title={folder}>{choices.folder === null ? folder : `${baseName(folder)}/`}</button></li>
        {/each}
        {#each choices.files as file (file)}
          <li>
            <button
              class="file"
              class:selected={file === chosen}
              onclick={() => pick(file)}
              ondblclick={() => req.kind === "file" && onchoose(file)}
              title={file}>{baseName(file)}</button
            >
          </li>
        {/each}
        {#if choices.folders.length + choices.files.length === 0}
          <li class="muted">{wantsFile ? "No folders or matching files in here." : "No folders in here."}</li>
        {/if}
      </ul>
      {#if req.kind === "new file"}
        <label class="row name">File name <input class="grow" bind:value={name} onkeydown={(e) => e.key === "Enter" && choose()} /></label>
      {:else if req.kind === "file"}
        <p class="muted chosen">{selected ? `Chosen: ${selected}` : "No file chosen"}</p>
      {/if}
    {/if}
    <div class="row actions">
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" disabled={!chosen} onclick={choose} title={chosen ?? ""}>
        {req.kind === "folder" ? "Choose this folder" : req.kind === "file" ? "Choose this file" : "Choose"}
      </button>
    </div>
  </div>
</div>

<style>
  /* Above other modals, such as the settings asking. */
  .modal-backdrop {
    z-index: 110;
  }
  .modal {
    width: min(560px, 90vw);
  }
  .path {
    gap: 6px;
    align-items: center;
  }
  .path input,
  .name input {
    min-width: 0;
  }
  .entries {
    list-style: none;
    margin: 8px 0 0;
    padding: 4px;
    height: 280px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .entries li {
    padding: 2px 4px;
  }
  .entries button {
    width: 100%;
    text-align: left;
  }
  .file {
    border-color: transparent;
    background: transparent;
  }
  .file.selected {
    background: var(--selection);
  }
  .name {
    margin-top: 8px;
    gap: 6px;
    align-items: center;
  }
  .chosen {
    margin: 8px 0 0;
    overflow-wrap: anywhere;
  }
  .actions {
    margin-top: 12px;
  }
</style>
