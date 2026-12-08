<script lang="ts">
  // Shows the first queued text or confirmation dialog from `lib/ask`.
  import { asks } from "../lib/ask";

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
    if (ask?.kind === "text") ask.resolve(null);
    else ask?.resolve(false);
  }

  function accept() {
    if (ask?.kind === "text") ask.resolve(value);
    else ask?.resolve(true);
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") cancel();
    else if (e.key === "Enter") accept();
    else return;
    e.preventDefault();
  }
</script>

{#if ask}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onkeydown={keydown}>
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
</style>
