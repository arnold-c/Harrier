<script lang="ts">
  // The plan as a calendar: a feed file rewritten on every plan change (put
  // it in a synced folder and subscribe to it), and optionally a local URL
  // calendar apps can subscribe to.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { CalendarFeed, CalendarFeedStatus } from "../../api/bindings";
  import { chooseLocation } from "../../lib/dialog";

  let status = $state<CalendarFeedStatus | null>(null);
  let feed = $state<CalendarFeed | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    try {
      status = await api.calendarFeedGet();
      feed = { ...status.feed };
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function save() {
    if (!feed) return;
    try {
      status = await api.calendarFeedSet(feed);
      feed = { ...status.feed };
      error = status.error;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function choosePath() {
    const p = await chooseLocation("new file", "Calendar feed file", {
      name: "Calendar",
      extensions: ["ics"],
      defaultPath: "harrier-plan.ics",
      current: status?.path ?? null,
    });
    if (p && feed) {
      feed.path = p;
      await save();
    }
  }
</script>

<h3>Calendar feed</h3>
<p class="muted">
  Planned workouts and events as an iCalendar feed. The file is rewritten whenever the plan changes: keep it in a synced folder
  (iCloud Drive, Dropbox) and subscribe to it, or serve it and subscribe to the URL.
</p>
{#if feed}
  <label class="row"><input type="checkbox" bind:checked={feed.enabled} onchange={save} /> Keep a calendar feed</label>
  {#if feed.enabled}
    <div class="row">
      <span class="muted">File:</span>
      <code class="grow">{status?.path}</code>
      <button onclick={choosePath}>Choose…</button>
    </div>
    <div class="row">
      <label>Days back <input type="number" min="0" class="num" bind:value={feed.days_back} onchange={save} /></label>
      <label>Days ahead <input type="number" min="1" class="num" bind:value={feed.days_ahead} onchange={save} /></label>
    </div>
    <label class="row"><input type="checkbox" bind:checked={feed.serve} onchange={save} /> Serve it for subscriptions on port <input type="number" class="num" bind:value={feed.port} onchange={save} /></label>
    {#if feed.serve}
      <label class="row"><input type="checkbox" bind:checked={feed.lan} onchange={save} /> To other devices on this network (anyone on it can read your plan)</label>
      {#if status?.url}
        <p>Subscribe to <code>{status.url.replace(/^http:/, "webcal:")}</code>{#if feed.lan}, or from another device, this computer's address instead of localhost{/if}.</p>
      {/if}
    {/if}
  {/if}
{/if}
{#if error}<p class="error">{error}</p>{/if}

<style>
  .row {
    display: flex;
    gap: 8px;
    align-items: center;
    margin: 4px 0;
  }
  .num {
    width: 80px;
  }
</style>
