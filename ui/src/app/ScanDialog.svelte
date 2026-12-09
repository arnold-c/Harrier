<script lang="ts">
  // Scans the watched folders now for files not yet seen, over a chosen
  // timeframe of file modification times (all files by default).
  import { api, errorMessage } from "../api/client";
  import { notify } from "../lib/ask";
  import { scanOpen } from "./review";

  const CHOICES: { label: string; days: number | null }[] = [
    { label: "All files", days: null },
    { label: "Modified in the last day", days: 1 },
    { label: "Modified in the last week", days: 7 },
    { label: "Modified in the last 30 days", days: 30 },
    { label: "Modified in the last 90 days", days: 90 },
    { label: "Modified in the last year", days: 365 },
  ];
  const CUSTOM = "custom";

  let choice = $state("all");
  let custom = $state(14);
  let error = $state<string | null>(null);
  let busy = $state(false);

  $effect(() => {
    // Each opening starts from all files.
    if ($scanOpen) {
      choice = "all";
      error = null;
    }
  });

  const days = $derived(
    choice === CUSTOM ? Math.max(1, Math.round(custom)) : (CHOICES.find((c) => String(c.days ?? "all") === choice)?.days ?? null),
  );

  async function scan() {
    busy = true;
    try {
      const job = await api.autoImportScan(days);
      if (job === null) {
        error = "The auto-import is off or has no folders. Set it up in Settings → Auto-import.";
        return;
      }
      notify(days === null ? "Scanning the watched folders…" : `Scanning files modified in the last ${days} days…`);
      scanOpen.set(false);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  const close = () => scanOpen.set(false);

  function focus(node: HTMLElement) {
    queueMicrotask(() => node.focus());
  }
</script>

{#if $scanOpen}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onkeydown={(e) => e.key === "Escape" && close()}>
    <div class="modal" role="dialog" aria-modal="true" aria-label="Scan the watched folders">
      <h3>Scan the watched folders</h3>
      <p class="muted">
        Reads files Harrier has not seen yet: new activities are imported, or wait for review if review is on. Files
        already imported or not offered again are skipped. A shorter timeframe is quicker for a large folder.
      </p>
      <label class="row">
        Timeframe
        <select bind:value={choice} use:focus>
          {#each CHOICES as c (c.label)}<option value={String(c.days ?? "all")}>{c.label}</option>{/each}
          <option value={CUSTOM}>Modified in the last … days</option>
        </select>
        {#if choice === CUSTOM}
          <input class="days" type="number" min="1" step="1" bind:value={custom} aria-label="Days" /> days
        {/if}
      </label>
      {#if error}<p class="error">{error}</p>{/if}
      <div class="row actions">
        <span class="grow"></span>
        <button onclick={close}>Cancel</button>
        <button class="primary" disabled={busy} onclick={scan}>Scan</button>
      </div>
    </div>
  </div>
{/if}

<style>
  h3 {
    margin: 0 0 8px;
  }
  .days {
    width: 5em;
  }
  .actions {
    margin-top: 12px;
  }
</style>
