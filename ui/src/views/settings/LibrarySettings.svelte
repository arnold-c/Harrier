<script lang="ts">
  // The library: where it is, catching every athlete up, backups, and
  // starting over; and the Harrier server whose library the app shows instead of
  // its own, which can be switched for another without going back to the
  // Mac's first. A page served by a server can't move, restore or reset
  // the library: that is done on the server's computer. Its backup folder
  // is a folder there, chosen by looking through the server's folders
  // (only those its backup roots allow, when it has some), and its
  // backups stay there. Backups go into the backup folder on request, on
  // a cron schedule and when a client closes; a server's environment can
  // fix the last two in place of these settings.
  import { onMount } from "svelte";
  import { api, connectApp, disconnectApp, inAppShell, inTauri, onJobProgress, servedByServer, serverVersion } from "../../api/client";
  import type { BackupStatus } from "../../api/client";
  import { exportLibraryDialog } from "../../app/library";
  import { describe } from "../../lib/backup-schedule";
  import { askConfirm } from "../../lib/ask";
  import { chooseLocation } from "../../lib/dialog";
  import { Feedback } from "./feedback.svelte";
  import BackupSchedule from "./BackupSchedule.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";
  import { recomputeEveryAthlete } from "../../state/athletes";

  const feedback = new Feedback();
  const backupFeedback = new Feedback();
  const served = servedByServer();
  let location = $state("");
  let backupFolder = $state<string | null>(null);
  let backups = $state<BackupStatus | null>(null);
  let serverAddress = $state("");

  /** How many backups may be kept; any other number set before stays offered. */
  const KEEP = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 14, 20, 30, 50, 100];
  const keepChoices = $derived.by(() => {
    const current = backups?.options.keep;
    return current && !KEEP.includes(current) ? [...KEEP, current].sort((a, b) => a - b) : KEEP;
  });

  /** The library's own schedule, in words. */
  function scheduleText(cron: string | null | undefined): string {
    if (!cron) return "no schedule";
    const words = describe(cron);
    return words ? `${words[0].toLowerCase()}${words.slice(1)}, cron ${cron}` : `cron ${cron}`;
  }

  function keeping(n: number | null | undefined): string {
    return n ? `The ${n} most recent backup${n === 1 ? "" : "s"}` : "All backups";
  }

  onMount(() => {
    if (!inTauri()) return;
    void (async () => {
      location = await api.libraryLocation();
      backupFolder = await api.backupFolder();
      showBackups(await api.backupStatus());
    })();
    // A backup made meanwhile, on request, on schedule or on close.
    const unlisten = onJobProgress(async (p) => {
      if (p.finished && p.label === "Backup") showBackups(await api.backupStatus());
    });
    return () => void unlisten.then((f) => f());
  });

  function showBackups(status: BackupStatus) {
    backups = status;
  }

  /** Saves the library's own backup options, as changed by `change`. */
  async function setBackupOptions(change: { on_close?: boolean; schedule?: string | null; keep?: number | null }) {
    if (!backups) return;
    const current = backups;
    await backupFeedback.run(async () => showBackups(await api.setBackupOptions({ ...current.options, ...change })));
  }

  function when(iso: string): string {
    return new Date(iso).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
  }

  /** Sets the folder backups go into, or with null, asks each time. */
  async function setBackupFolder(folder: string | null) {
    await backupFeedback.run(async () => {
      await api.setBackupFolder(folder);
      backupFolder = folder;
      // A folder outside the allowed ones, or none, changes the warning.
      showBackups(await api.backupStatus());
    });
  }

  async function chooseBackupFolder() {
    const f = await chooseLocation("folder", "Folder for backups", { current: backupFolder, backup: true });
    if (f) await setBackupFolder(f);
  }

  async function moveLibrary() {
    const f = await chooseLocation("folder", "Choose the library folder (an existing library or an empty folder)", { current: location });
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
  <label>Every athlete
    <span class="stack">
      <span class="row">
        <button onclick={recomputeEveryAthlete} title="Also in the File menu">Recompute metrics for every athlete</button>
      </span>
      <span class="muted">
        An athlete's files are re-read after Harrier learns to read more of them, and their out-of-date metrics computed, when a window first
        opens them. This does it for every athlete now, in the background.
      </span>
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

<h3>Backups</h3>
<FeedbackLine feedback={backupFeedback} />
{#if backups?.problem}<p class="error" role="alert">⚠ {backups.problem}</p>{/if}
<p class="muted">
  A backup is a folder holding the database, the original files, plugins and chart scripts. With a backup folder set, each goes into a folder of its own there, named by its date and time.
  {#if served}A server's backups stay on the server: without a backup folder there is no backup.{/if}
</p>
<div class="fields">
  <label>Backup folder
    <span class="row">
      {#if backupFolder}
        <code class="grow">{backupFolder}</code>{#if served}<span class="muted">on the server</span>{/if}
      {:else}
        <span class="grow muted">{served ? "None: backups are off" : "None: Harrier asks where each time"}</span>
      {/if}
      <button onclick={chooseBackupFolder}>Choose…</button>
      {#if backupFolder}<button onclick={() => setBackupFolder(null)} title={served ? "Stop backing up" : "Ask where to save each backup"}>Clear</button>{/if}
    </span>
  </label>
  <label>Back up
    <span class="row">
      <button onclick={exportLibraryDialog} disabled={served && !backupFolder}>{backupFolder ? "Back up now" : "Export library…"}</button>
      {#if !served}<button onclick={restore}>Restore from backup…</button>{/if}
    </span>
  </label>
  {#if backups}
    <label>On close
      <span class="stack">
        <span class="row">
          <input
            type="checkbox"
            checked={backups.fixed_on_close ?? backups.options.on_close ?? false}
            disabled={backups.fixed_on_close !== null}
            onchange={(e) => setBackupOptions({ on_close: e.currentTarget.checked })}
          />
          <span class="grow">
            {served ? "Back up each time the Harrier app or a browser tab showing this library closes" : "Back up each time Harrier quits (it waits for the backup)"}
          </span>
        </span>
        {#if backups.fixed_on_close !== null}
          {@render overridden("HARRIER_BACKUP_ON_CLOSE", backups.options.on_close ? "on" : "off")}
        {/if}
      </span>
    </label>
    <div class="field">Schedule
      {#if backups.fixed_schedule !== null}
        <span class="stack">
          <span>{describe(backups.fixed_schedule) ?? "A custom schedule"} (cron <code>{backups.fixed_schedule}</code>)</span>
          {@render overridden("HARRIER_BACKUP_SCHEDULE", scheduleText(backups.options.schedule))}
        </span>
      {:else}
        <BackupSchedule
          value={backups.options.schedule ?? null}
          clock={served ? "the server's time" : "this Mac's time"}
          onchange={(cron) => setBackupOptions({ schedule: cron })}
        />
      {/if}
    </div>
    <div class="field">Keep
      <span class="row">
        {#if backups.fixed_keep !== null}
          <span class="stack grow">
            <span>{keeping(backups.fixed_keep)}</span>
            {@render overridden("HARRIER_BACKUP_KEEP", keeping(backups.options.keep).replace(/^./, (c) => c.toLowerCase()))}
          </span>
        {:else}
          <select
            value={backups.options.keep ?? 0}
            onchange={(e) => setBackupOptions({ keep: Number(e.currentTarget.value) || null })}
            aria-label="How many backups to keep"
          >
            <option value={0}>All backups</option>
            {#each keepChoices as n (n)}<option value={n}>{keeping(n)}</option>{/each}
          </select>
          <span class="grow muted">
            {#if backups.options.keep}After each backup into the backup folder, older backups Harrier made there are deleted.{:else}Nothing is deleted.{/if}
          </span>
        {/if}
      </span>
    </div>
    <div class="field">Next
      <span class="row muted">
        {#if backups.next}{when(backups.next)}{:else}No scheduled backup{/if}
      </span>
    </div>
    <div class="field">Last
      <span class="row">
        {#if !backups.last}<span class="muted">None yet</span>
        {:else if backups.last.error}<span class="error">{when(backups.last.at)}: {backups.last.error}</span>
        {:else}<span>
            {when(backups.last.at)}: <code>{backups.last.path}</code>
            {#if backups.last.removed}<span class="muted">(deleted {backups.last.removed} older)</span>{/if}
          </span>{/if}
      </span>
    </div>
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

<!-- A backup setting the server fixes: which side wins, and what becomes of the library's own. -->
{#snippet overridden(variable: string, own: string)}
  <span class="muted">
    Set on the server by <code>{variable}</code>, which takes the place of this setting. The library's own choice ({own}) is kept, not used, and applies
    again if the server stops setting <code>{variable}</code>.
  </span>
{/snippet}

<style>
  .stack {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
