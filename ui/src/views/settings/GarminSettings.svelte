<script lang="ts">
  // Garmin Connect: the Personal API key the user created on Garmin
  // Connect (pasted, or got from a password manager's command), syncing
  // new activities automatically or on demand, and whether they wait for
  // review.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri, onJobProgress, servedByServer } from "../../api/client";
  import type { GarminStatus, GarminSync } from "../../api/client";
  import { askConfirm, notify } from "../../lib/ask";

  const DEFAULTS: Required<GarminSync> = {
    enabled: false,
    interval_minutes: 60,
    review: true,
    since: null,
  };
  const INTERVALS = [15, 30, 60, 120, 240, 720];
  const KEY_PAGE = "https://connect.garmin.com/app/settings/personalApiToken";

  let options = $state<Required<GarminSync>>({ ...DEFAULTS });
  let status = $state<GarminStatus | null>(null);
  let key = $state("");
  let command = $state("");
  let saving = $state(false);
  // A server refuses commands from a page: they would run on its computer.
  const commandsHere = !servedByServer();
  let fetchFrom = $state("");
  let error = $state<string | null>(null);

  async function refresh() {
    status = await api.garminStatus();
  }

  onMount(() => {
    if (!inTauri()) return;
    (async () => {
      try {
        options = { ...DEFAULTS, ...(await api.garminGet()) };
        await refresh();
      } catch (e) {
        error = errorMessage(e);
      }
    })();
    const offJobs = onJobProgress((p) => {
      if (p.finished && p.label === "Garmin Connect") refresh().catch(() => {});
    });
    return () => {
      offJobs.then((f) => f());
    };
  });

  async function save(change: Partial<GarminSync>) {
    const next = { ...options, ...change };
    try {
      await api.garminSet(next);
      options = next;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function run(action: () => Promise<unknown>) {
    try {
      await action();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Connects with what `connect` sets, checking it with Garmin first. */
  const connectWith = (connect: () => Promise<GarminStatus>, done: () => void) =>
    run(async () => {
      saving = true;
      const connected = await connect().finally(() => (saving = false));
      status = connected;
      done();
      notify(`Connected to Garmin Connect${connected.account ? ` as ${connected.account}` : ""}.`);
    });

  const saveKey = () => key.trim() && connectWith(() => api.garminSetKey(key), () => (key = ""));

  const useCommand = () =>
    command.trim() && connectWith(() => api.garminSetKeyCommand(command), () => (command = ""));

  const forgetKey = () =>
    run(async () => {
      const question = status?.key_command
        ? "Stop getting the key from the command? Automatic sync stops until you set a key or command again."
        : "Forget the Personal API key? Automatic sync stops until you enter one again. The key keeps working until it expires, unless you also delete it on Garmin Connect.";
      if (!(await askConfirm(question, { action: status?.key_command ? "Forget command" : "Forget key" }))) return;
      status = await api.garminForgetKey();
    });

  const syncNow = () => run(() => api.garminSync(null));

  const fetchSince = () =>
    run(async () => {
      if (!fetchFrom) return;
      const again = await api.garminFetchAgain(fetchFrom);
      await api.garminSync(fetchFrom);
      notify(
        again > 0
          ? `Fetching from ${fetchFrom}, including ${again} ${again === 1 ? "activity" : "activities"} fetched before.`
          : `Fetching from ${fetchFrom}.`,
      );
    });

  const when = (iso: string | null) => (iso ? new Date(iso).toLocaleString() : "never");
</script>

<h3>Garmin Connect</h3>
<p class="muted">
  Harrier fetches the original files of new activities from your Garmin Connect account and reads them like files from a
  watched folder: they wait for review (or are imported at once), recordings of the same session stack, and activities you
  skip for good or delete are not fetched again. It uses Garmin's Personal API, with a key you create on Garmin Connect:
  Harrier keeps the key in a file only you can read, or a password manager supplies it each time Harrier starts. Each athlete
  has their own key and account: these settings are the athlete this window shows.
</p>
{#if error}<p class="error">{error}</p>{/if}
<div class="form">
  {#if status?.key_env}
    <div class="row">
      <span class="grow">
        {#if status.connected}
          Connected, with the key in <code>{status.key_env}</code>
        {:else}
          <span class="error">
            <code>{status.key_env}</code> holds a secret reference, not a key: start Harrier through your password manager.
          </span>
        {/if}
      </span>
      <button onclick={syncNow} disabled={!status.connected} title="Fetch new activities now">Sync now</button>
    </div>
  {:else if status?.connected}
    <div class="row">
      <span class="grow">
        Connected{status.account ? ` as ${status.account}` : ""}{#if status.key_command}, with the key from
          <code>{status.key_command}</code>{/if}
      </span>
      <button onclick={syncNow} title="Fetch new activities now">Sync now</button>
      <button onclick={forgetKey}>{status.key_command ? "Forget command" : "Forget key"}</button>
    </div>
  {:else}
    <p class="muted note">
      Signed in to Garmin Connect on the web, open <code class="select">{KEY_PAGE}</code>, choose Create Key, accept the terms
      and pick how long the key lasts. Garmin shows the key once: paste it here, or keep it in your password manager.
    </p>
    <form
      class="row"
      onsubmit={(e) => {
        e.preventDefault();
        saveKey();
      }}
    >
      <input class="grow" type="password" autocomplete="off" placeholder="Personal API key" bind:value={key} />
      <button type="submit" disabled={saving || !key.trim()}>{saving ? "Checking…" : "Save key"}</button>
    </form>
    {#if commandsHere}
      <form
        class="row"
        title="Harrier runs it now, then only when it needs a new token from Garmin, about once a day. It must print the key alone."
        onsubmit={(e) => {
          e.preventDefault();
          useCommand();
        }}
      >
        <input
          class="grow mono"
          autocomplete="off"
          spellcheck="false"
          placeholder="Or a command that prints it: pass-cli item view pass://Personal/Garmin/api_key"
          bind:value={command}
        />
        <button type="submit" disabled={saving || !command.trim()}>{saving ? "Checking…" : "Use command"}</button>
      </form>
    {:else}
      <p class="muted note">
        To get the key from a password manager instead: this page comes from harrier-server, which does not let pages set a
        command, as anyone who can reach the server could then run programs on its computer. In a terminal on that computer,
        in a checkout of Harrier's repository, run
        <code class="select">cargo run -p harrier-cli -- garmin set-key-command 'pass-cli item view pass://&lt;vault&gt;/&lt;item&gt;/&lt;field&gt;'</code>;
        the server picks it up at its next sync.
      </p>
    {/if}
  {/if}
  {#if status}
    <p class="muted indent note">
      Last sync: {when(status.last_sync)}; {status.fetched}
      {status.fetched === 1 ? "activity" : "activities"} fetched into this library.
      {#if status.last_error}<br /><span class="error">Last problem: {status.last_error}</span>{/if}
    </p>
  {/if}
  <label class="check">
    <input type="checkbox" checked={options.enabled} onchange={(e) => save({ enabled: (e.target as HTMLInputElement).checked })} />
    Sync automatically, at start-up and every
    <select
      value={options.interval_minutes}
      onchange={(e) => save({ interval_minutes: Number((e.target as HTMLSelectElement).value) })}
    >
      {#each INTERVALS as m (m)}
        <option value={m}>{m < 60 ? `${m} minutes` : m === 60 ? "hour" : `${m / 60} hours`}</option>
      {/each}
    </select>
  </label>
  <label class="check" title="Off: new activities are imported at once, and likely duplicates are reported">
    <input type="checkbox" checked={options.review} onchange={(e) => save({ review: (e.target as HTMLInputElement).checked })} />
    Review new activities before importing them
  </label>
  <label class="check" title="Each sync looks back two weeks from the last one; the first looks back 30 days, or to this day">
    Never fetch activities from before
    <input
      type="date"
      value={options.since ?? ""}
      onchange={(e) => save({ since: (e.target as HTMLInputElement).value || null })}
    />
  </label>
  <div class="row" title="Also fetches activities fetched before, which are recognised if still in the library">
    Fetch everything from
    <input type="date" bind:value={fetchFrom} />
    <button onclick={fetchSince} disabled={!fetchFrom || !status?.connected}>Fetch</button>
  </div>
  {#if status?.key_env}
    <p class="muted indent note">
      The key in <code>{status.key_env}</code> takes the place of one saved here. Keys expire after the time you chose; Garmin
      emails a reminder a week before. Then create a new one and put it in your password manager.
    </p>
  {:else if status?.key_command}
    <p class="muted indent note">
      Harrier runs the command when it needs a new token from Garmin, about once a day. Keys expire after the time you chose;
      Garmin emails a reminder a week before. Then create a new one and put it in your password manager.
    </p>
  {:else if status?.key_path}
    <p class="muted indent note">
      Key: <code>{status.key_path}</code>. Keys expire after the time you chose; Garmin emails a reminder a week before. Then
      create a new one and enter it here.
    </p>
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
    margin: 0;
  }
  .select {
    user-select: all;
  }
  .mono {
    font-family: var(--mono);
  }
</style>
