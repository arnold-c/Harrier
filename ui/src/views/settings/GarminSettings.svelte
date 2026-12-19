<script lang="ts">
  // Garmin Connect: signing in on Garmin's own page (or with tokens
  // python-garminconnect saved), syncing new activities automatically or
  // on demand, and whether they wait for review.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri, onGarminSignIn, onJobProgress } from "../../api/client";
  import type { GarminStatus, GarminSync } from "../../api/client";
  import { askConfirm, notify } from "../../lib/ask";
  import { pickFile } from "../../lib/dialog";

  const DEFAULTS: Required<GarminSync> = {
    enabled: false,
    interval_minutes: 60,
    review: true,
    since: null,
  };
  const INTERVALS = [15, 30, 60, 120, 240, 720];

  let options = $state<Required<GarminSync>>({ ...DEFAULTS });
  let status = $state<GarminStatus | null>(null);
  let signingIn = $state(false);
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
    const offSignIn = onGarminSignIn(async (s) => {
      signingIn = false;
      error = s.error;
      if (s.signed_in) notify(`Signed in to Garmin Connect${s.account ? ` as ${s.account}` : ""}.`);
      await refresh().catch(() => {});
    });
    const offJobs = onJobProgress((p) => {
      if (p.finished && p.label === "Garmin Connect") refresh().catch(() => {});
    });
    return () => {
      offSignIn.then((f) => f());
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

  const signIn = () =>
    run(async () => {
      signingIn = true;
      await api.garminSignIn();
    }).finally(() => {
      if (error) signingIn = false;
    });

  const useTokens = () =>
    run(async () => {
      const path = await pickFile("python-garminconnect tokens (garmin_tokens.json)", ["json"]);
      if (path) status = await api.garminUseTokens(path);
    });

  const signOut = () =>
    run(async () => {
      if (!(await askConfirm("Sign out of Garmin Connect? Automatic sync stops until you sign in again.", { action: "Sign out" })))
        return;
      status = await api.garminSignOut();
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
  skip for good or delete are not fetched again. You sign in on Garmin's own page; Harrier keeps only the sign-in tokens, in
  a file only you can read.
</p>
<p class="muted note">
  Garmin offers no API to individuals, so this uses the Connect app's own interface, as python-garminconnect does. Garmin may
  change it without notice, and may not allow it in its terms.
</p>
{#if error}<p class="error">{error}</p>{/if}
<div class="form">
  <div class="row">
    {#if status?.signed_in}
      <span class="grow">Signed in{status.account ? ` as ${status.account}` : ""}</span>
      <button onclick={syncNow} title="Fetch new activities now">Sync now</button>
      <button onclick={signOut}>Sign out</button>
    {:else}
      <span class="grow muted">{signingIn ? "Waiting for you to sign in in the Garmin window…" : "Not signed in"}</span>
      <button onclick={signIn} disabled={signingIn}>Sign in…</button>
      <button onclick={useTokens} title="The garmin_tokens.json python-garminconnect saved, usually in ~/.garminconnect">
        Use python-garminconnect tokens…
      </button>
    {/if}
  </div>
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
    <button onclick={fetchSince} disabled={!fetchFrom || !status?.signed_in}>Fetch</button>
  </div>
  {#if status?.tokens_path}
    <p class="muted indent note">Tokens: <code>{status.tokens_path}</code></p>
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
</style>
