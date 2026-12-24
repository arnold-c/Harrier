<script lang="ts">
  // The bike maintenance link: keeps bikes and activities' bikes in step
  // with a bike maintenance server. Each app chooses whether it sends its
  // changes and whether it takes the other's; a direction flows only when
  // both agree, and the summary says which setting stops one.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { BikeLinkOptions, BikeLinkStatus } from "../../api/client";
  import { batchLabel, directionLabel, directionStatus, onOff, takeMode, takesLabel, withTakeMode } from "../../lib/bike-link";
  import type { TakeMode } from "../../lib/bike-link";
  import { restoreEquipment } from "../../lib/equipment.svelte";
  import { showFullScreen } from "../../app/review";
  import { closeSettings } from "../../app/settings";
  import { bumpData } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let status = $state<BikeLinkStatus | null>(null);
  let edited = $state<BikeLinkOptions | null>(null);
  let token = $state("");
  let syncing = $state(false);

  const options = $derived(edited ?? status?.options ?? null);
  const batched = $derived((options?.settings?.batch_minutes ?? 0) > 0);

  onMount(() => {
    if (!inTauri()) return;
    feedback.run(async () => {
      status = await api.bikeLinkStatus();
    });
  });

  function change(update: Partial<BikeLinkOptions>) {
    if (options) edited = { ...options, ...update };
  }

  function changeSettings(update: Partial<NonNullable<BikeLinkOptions["settings"]>>) {
    if (options?.settings) change({ settings: { ...options.settings, ...update } });
  }

  function save() {
    if (!options) return;
    feedback.run(async () => {
      status = await api.bikeLinkSet({ ...options, token });
      edited = null;
      token = "";
    }, "Saved; syncing.");
  }

  function syncNow() {
    syncing = true;
    feedback
      .run(async () => {
        try {
          status = await api.bikeLinkSync();
        } finally {
          status = await api.bikeLinkStatus();
        }
        await restoreEquipment();
        bumpData();
      }, "Synced.")
      .finally(() => (syncing = false));
  }

  function review() {
    closeSettings();
    showFullScreen({ kind: "bikes" });
  }

  const when = (iso: string | null | undefined) => (iso ? new Date(iso).toLocaleString() : "never");
  const read = (e: Event) => (e.target as HTMLInputElement).value;
</script>

<h4>Bike maintenance</h4>
<FeedbackLine {feedback} />
<p class="muted">
  Keeps your bikes and each activity's bike in step with a bike maintenance server. Harrier checks it every minute, and sends
  your changes straight away unless you batch them. Bikes from bike maintenance wait for review in Settings → Equipment;
  activities given different bikes in the two apps wait in Bike review, where you keep one, rather than either being
  overwritten.
</p>
{#if status && options}
  <table class="directions">
    <thead><tr><th>Direction</th><th>Sender sends</th><th>Receiver takes</th><th>Status</th></tr></thead>
    <tbody>
      {#each status.directions as d (d.from)}
        <tr class:stopped={!d.flows}>
          <td>{directionLabel(d)}</td>
          <td>{onOff(d.sends)}{#if d.sends} ({batchLabel(d.batch_minutes)}){/if}</td>
          <td>{takesLabel(d)}</td>
          <td>{directionStatus(d)}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="muted note">
    Last sync: {when(status.last_sync)}.
    {#if status.last_error}<br /><span class="error">Last problem: {status.last_error}</span>{/if}
  </p>
  {#if status.counts.conflicts || status.counts.proposals || status.counts.bikes_to_review}
    {@const waiting = status.counts.conflicts + status.counts.proposals}
    <div class="row">
      {#if waiting}
        <button onclick={review}>
          Review {waiting} bike {waiting === 1 ? "change" : "changes"}{#if status.counts.proposals}
            ({status.counts.proposals} to approve){/if}
        </button>
      {/if}
      {#if status.counts.bikes_to_review}
        <span class="muted">{status.counts.bikes_to_review} {status.counts.bikes_to_review === 1 ? "bike" : "bikes"} from bike maintenance to review in Settings → Equipment.</span>
      {/if}
    </div>
  {/if}

  <div class="form">
    <label class="check">
      <input type="checkbox" checked={options.enabled} onchange={(e) => change({ enabled: (e.target as HTMLInputElement).checked })} />
      Link with bike maintenance
    </label>
    <label class="field">
      Address
      <input class="grow" placeholder="https://mini.example.ts.net" value={options.url} onchange={(e) => change({ url: read(e) })} />
    </label>
    <label class="field" title="From the Harrier link panel on bike maintenance's overview">
      Link token
      {#if status.token_env}
        <span class="muted">from <code>{status.token_env}</code></span>
      {:else}
        <input
          class="grow"
          type="password"
          autocomplete="off"
          placeholder={status.token_set ? "kept; enter a new one to replace it" : "from bike maintenance's overview"}
          bind:value={token}
          oninput={() => change({})}
        />
      {/if}
    </label>
    <label class="check">
      <input type="checkbox" checked={options.settings?.send ?? true} onchange={(e) => changeSettings({ send: (e.target as HTMLInputElement).checked })} />
      Send Harrier's changes to bike maintenance
    </label>
    <label class="check" title="After approval, bike maintenance's changes wait in Bike review instead of being written">
      Take bike maintenance's changes
      <select
        value={takeMode({ receive: options.settings?.receive ?? true, review: options.settings?.review ?? false })}
        onchange={(e) => {
          const mode = (e.target as HTMLSelectElement).value as TakeMode;
          const current = { receive: options.settings?.receive ?? true, review: options.settings?.review ?? false };
          changeSettings(withTakeMode(current, mode));
        }}
      >
        <option value="auto">automatically</option>
        <option value="ask">after I approve each one</option>
        <option value="off">no</option>
      </select>
    </label>
    <label class="check">
      Send
      <select value={batched ? "batch" : "now"} onchange={(e) => changeSettings({ batch_minutes: (e.target as HTMLSelectElement).value === "batch" ? 60 : 0 })}>
        <option value="now">at once</option>
        <option value="batch">in batches</option>
      </select>
      {#if batched}
        every
        <input
          class="minutes"
          type="number"
          min="1"
          max="10080"
          value={options.settings?.batch_minutes}
          onchange={(e) => changeSettings({ batch_minutes: Math.max(1, Math.round((e.target as HTMLInputElement).valueAsNumber || 1)) })}
        />
        minutes
      {/if}
    </label>
    <p class="muted note">
      {#if status.harrier_url}
        Bike maintenance's reviews open activities here at <code>{status.harrier_url}</code>, the address harrier-server
        serves this library at.
      {:else}
        Bike maintenance's reviews can open activities here only when harrier-server serves the library, at its address.
      {/if}
    </p>
    <div class="row">
      <button class="primary" onclick={save} disabled={!edited}>Save</button>
      <button onclick={syncNow} disabled={syncing || !status.options.enabled}>{syncing ? "Syncing…" : "Sync now"}</button>
    </div>
  </div>
{/if}

<style>
  h3 {
    margin: 4px 0 8px;
  }
  .directions {
    width: 100%;
    margin-bottom: 4px;
  }
  .stopped td:last-child {
    color: var(--danger, #c0392b);
  }
  .note {
    margin: 0 0 8px;
  }
  .form {
    display: grid;
    gap: 8px;
  }
  .check,
  .field {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .field {
    flex-wrap: wrap;
  }
  .minutes {
    width: 6em;
  }
</style>
