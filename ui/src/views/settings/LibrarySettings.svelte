<script lang="ts">
  // The library: where it is, recomputing metrics, backups, and starting
  // over; and the Harrier server whose library the app shows instead of
  // its own, which can be switched for another without going back to the
  // Mac's first. A page served by a server can't move, restore or reset
  // the library: that is done on the server's computer.
  import { onMount } from "svelte";
  import { api, connectApp, disconnectApp, inAppShell, inTauri, servedByServer, serverVersion } from "../../api/client";
  import { exportLibraryDialog } from "../../app/library";
  import { askConfirm } from "../../lib/ask";
  import { chooseLocation } from "../../lib/dialog";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  const served = servedByServer();
  let location = $state("");
  let serverAddress = $state("");

  onMount(async () => {
    if (inTauri()) location = await api.libraryLocation();
  });

  async function moveLibrary() {
    const f = await chooseLocation("folder", "Choose the library folder (an existing library or an empty folder)");
    if (f && (await askConfirm(`Switch to the library in ${f}? Harrier will restart.`, { action: "Switch" }))) await feedback.run(() => api.setLibraryLocation(f));
  }

  async function restore() {
    const f = await chooseLocation("folder", "Choose a backup folder to restore");
    if (f && (await askConfirm("Replace the current library with this backup? Harrier will restart.", { action: "Restore", danger: true }))) await feedback.run(() => api.restoreLibrary(f));
  }

  async function reset() {
    const sure = await askConfirm(
      "Delete every activity, setting, theme, sport, page, plugin and chart script in this library and start with an empty one? This cannot be undone: export a backup first to keep a copy. Harrier will restart.",
      { action: "Reset library", danger: true },
    );
    if (sure) await feedback.run(() => api.resetLibrary());
  }

  /** Shows another server's library: from a server's page, the app framing it connects. */
  async function connect() {
    const address = serverAddress.trim();
    const current = served ? "this server's" : "this Mac's";
    if (address && (await askConfirm(`Show the library of the Harrier server at ${address} instead of ${current}? Harrier will restart.`, { action: "Connect" }))) {
      await feedback.run(() => (served ? connectApp(address) : api.connectServer(address)));
    }
  }

  async function disconnect() {
    if (await askConfirm("Go back to this Mac's own library? Harrier will restart.", { action: "Disconnect" })) disconnectApp();
  }
</script>

<h3>Library</h3>
<FeedbackLine {feedback} />
<div class="fields">
  {#if served}
    <div class="field">Location <span class="row"><code class="grow">{location}</code><span class="muted">on the server</span></span></div>
  {:else}
    <label>Location <span class="row"><code class="grow">{location}</code><button onclick={moveLibrary}>Change…</button></span></label>
  {/if}
  <label>Metrics <span class="row"><button onclick={() => feedback.run(() => api.recomputeMetrics(), "Recomputing in the background.")}>Recompute stale metrics</button></span></label>
  <label>Backup
    <span class="row">
      <button onclick={exportLibraryDialog}>Export library…</button>
      {#if !served}<button onclick={restore}>Restore from backup…</button>{/if}
    </span>
  </label>
  {#if !served}
    <label>Start over
      <span class="row">
        <button class="danger" onclick={reset} title="Delete everything in this library and start with an empty one">Reset library…</button>
      </span>
    </label>
  {/if}
</div>

<h3>Server</h3>
{#if served}
  <p class="muted">
    This library is served by harrier-server {serverVersion()} at <code>{window.location.origin}</code>. Its watched folders, food tracker, Garmin Connect sync and calendar feed run on the server's computer, so their folders and files are paths there.
  </p>
  {#if inAppShell()}
    <div class="fields">
      <label>Connection <span class="row"><span class="grow">Connected</span><button onclick={disconnect}>Use this Mac's library…</button></span></label>
      {@render address("Other server")}
    </div>
  {/if}
{:else if inTauri()}
  <p class="muted">
    Show the library of a Harrier server, such as one on an always-on Mac reached over Tailscale, instead of this Mac's. Edits go straight to the server's library.
  </p>
  <div class="fields">
    {@render address("Address")}
  </div>
{/if}

{#snippet address(label: string)}
  <label>{label}
    <span class="row">
      <input class="grow" bind:value={serverAddress} placeholder="harrier.example.com or http://127.0.0.1:3100" onkeydown={(e) => e.key === "Enter" && connect()} />
      <button onclick={connect} disabled={!serverAddress.trim()}>Connect…</button>
    </span>
  </label>
{/snippet}
