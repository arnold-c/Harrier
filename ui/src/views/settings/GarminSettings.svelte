<script lang="ts">
  // Garmin Connect: the Personal API key the user created on Garmin
  // Connect, syncing new activities automatically or on demand, and
  // whether they wait for review.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri, onJobProgress } from "../../api/client";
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
  let saving = $state(false);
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

  const saveKey = () =>
    run(async () => {
      if (!key.trim()) return;
      saving = true;
      const connected = await api.garminSetKey(key).finally(() => (saving = false));
      status = connected;
      key = "";
      notify(`Connected to Garmin Connect${connected.account ? ` as ${connected.account}` : ""}.`);
    });

  const forgetKey = () =>
    run(async () => {
      if (
        !(await askConfirm(
          "Forget the Personal API key? Automatic sync stops until you enter one again. The key keeps working until it expires, unless you also delete it on Garmin Connect.",
          { action: "Forget key" },
        ))
      )
        return;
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
  skip for good or delete are not fetched again. It uses Garmin's Personal API, with a key you create on Garmin Connect;
  Harrier keeps the key in a file only you can read.
</p>
{#if error}<p class="error">{error}</p>{/if}
<div class="form">
  {#if status?.connected}
    <div class="row">
      <span class="grow">Connected{status.account ? ` as ${status.account}` : ""}</span>
      <button onclick={syncNow} title="Fetch new activities now">Sync now</button>
      <button onclick={forgetKey}>Forget key</button>
    </div>
  {:else}
    <p class="muted note">
      Signed in to Garmin Connect on the web, open <code class="select">{KEY_PAGE}</code>, choose Create Key, accept the terms
      and pick how long the key lasts. Garmin shows the key once: paste it here.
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
  {#if status?.key_path}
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
</style>
