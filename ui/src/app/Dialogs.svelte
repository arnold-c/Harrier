<script lang="ts">
  // Shows the first queued text, confirmation, message or path dialog
  // from `lib/ask`.
  import { asks } from "../lib/ask";
  import { escapeClose } from "../lib/escape";
  import PathBrowser from "./PathBrowser.svelte";

  const ask = $derived($asks[0] ?? null);
  let value = $state("");

  $effect(() => {
    if (ask?.kind === "text") value = ask.value;
  });

  function focus(node: HTMLElement) {
    queueMicrotask(() => {
      node.focus();
      if (node instanceof HTMLInputElement) node.select();
    });
  }

  function cancel() {
    if (ask?.kind === "text" || ask?.kind === "path") ask.resolve(null);
    else if (ask?.kind === "confirm") ask.resolve(false);
    else ask?.resolve();
  }

  function accept() {
    if (ask?.kind === "text") ask.resolve(value);
    else if (ask?.kind === "confirm") ask.resolve(true);
    else if (ask?.kind === "tell") ask.resolve();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      accept();
    }
  }
</script>

{#if ask?.kind === "path"}
  {#key ask}
    <PathBrowser request={ask.request} onchoose={ask.resolve} onclose={cancel} />
  {/key}
{:else if ask}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" use:escapeClose={cancel} onkeydown={keydown}>
    <div class="modal" role="dialog" aria-modal="true" aria-label={ask.title}>
      {#if ask.kind === "text"}
        <label>
          <h3>{ask.title}</h3>
          <input type="text" bind:value use:focus />
        </label>
        <div class="row actions">
          <span class="grow"></span>
          <button onclick={cancel}>Cancel</button>
          <button class="primary" onclick={accept}>OK</button>
        </div>
      {:else if ask.kind === "tell"}
        <h3>{ask.title}</h3>
        {#if ask.detail}<p class="muted detail">{ask.detail}</p>{/if}
        <div class="row actions">
          <span class="grow"></span>
          <button class="primary" onclick={accept} use:focus>OK</button>
        </div>
      {:else}
        <h3>{ask.title}</h3>
        <div class="row actions">
          <span class="grow"></span>
          <button onclick={cancel}>Cancel</button>
          <button class:danger={ask.danger} class:primary={!ask.danger} onclick={accept} use:focus>{ask.action}</button>
        </div>
      {/if}
    </div>
  </div>
{/if}

<style>
  /* Above other modals, which may be the ones asking. */
  .modal-backdrop {
    z-index: 110;
  }
  input {
    width: 100%;
    box-sizing: border-box;
  }
  .actions {
    margin-top: 12px;
  }
  /* Paragraphs of the detail on lines of their own. */
  .detail {
    white-space: pre-line;
  }
</style>
