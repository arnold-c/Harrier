<script lang="ts">
  // Chooses a folder on the server's computer by looking through its
  // folders: from the folders the server allows (its backup roots), or
  // when it allows any, from the home folder. Opens at `start` when that
  // can be listed. The path can be typed too, such as a new folder's in
  // the one shown; the server checks it when it is set.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { FolderChoices } from "../../api/client";
  import { escapeClose } from "../../lib/escape";

  let { title, start = null, onchoose, onclose }: { title: string; start?: string | null; onchoose: (folder: string) => void; onclose: () => void } = $props();

  let choices = $state<FolderChoices | null>(null);
  let typed = $state("");
  let error = $state<string | null>(null);

  /** Where Up goes: the folder above, or from an allowed folder, the list of them. */
  const up = $derived(choices?.parent ?? (choices?.restricted && choices.folder !== null ? null : undefined));

  async function open(folder: string | null) {
    try {
      choices = await api.backupFolderChoices(folder);
      typed = choices.folder ?? "";
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(async () => {
    await open(start);
    if (error && start !== null) await open(null);
  });

  function name(path: string): string {
    return path.split("/").filter(Boolean).pop() ?? path;
  }

  function choose() {
    if (typed.trim()) onchoose(typed.trim());
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal" role="dialog" aria-modal="true" aria-label={title}>
    <h3>{title}</h3>
    <p class="muted">
      {#if choices?.restricted}Folders on the server's computer that its backup roots allow.{:else}Folders on the server's computer.{/if}
    </p>
    {#if error}<p class="error">{error}</p>{/if}
    {#if choices}
      <div class="row path">
        <button onclick={() => open(up ?? null)} disabled={up === undefined} title="The folder above">↑</button>
        <input
          class="grow"
          bind:value={typed}
          placeholder={choices.folder === null ? "Allowed folders: open one, or type a path in one" : ""}
          onkeydown={(e) => e.key === "Enter" && open(typed.trim() || null)}
          title="Press Return to list this folder"
        />
      </div>
      <ul class="folders">
        {#each choices.folders as folder (folder)}
          <li><button onclick={() => open(folder)} title={folder}>{choices.folder === null ? folder : name(folder)}</button></li>
        {:else}
          <li class="muted">No folders in here.</li>
        {/each}
      </ul>
    {/if}
    <div class="row actions">
      <span class="grow"></span>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" disabled={!typed.trim()} onclick={choose}>Choose this folder</button>
    </div>
  </div>
</div>

<style>
  .modal {
    width: min(560px, 90vw);
  }
  .path {
    gap: 6px;
    align-items: center;
  }
  .path input {
    min-width: 0;
  }
  .folders {
    list-style: none;
    margin: 8px 0 0;
    padding: 4px;
    height: 280px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
  }
  .folders li {
    padding: 2px 4px;
  }
  .folders button {
    width: 100%;
    text-align: left;
  }
  .actions {
    margin-top: 12px;
  }
</style>
