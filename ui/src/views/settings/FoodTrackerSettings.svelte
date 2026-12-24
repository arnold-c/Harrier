<script lang="ts">
  // Food tracker: a SQLite database Harrier watches for weigh-ins, and
  // whether it brings in the trend weight worked out from them and uses
  // that for activities. Weight charts choose their line in their tile
  // settings.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { FoodTracker, FoodTrackerUser } from "../../api/client";
  import { chooseLocation } from "../../lib/dialog";

  const DEFAULTS: Required<FoodTracker> = {
    enabled: false,
    path: null,
    user: null,
    trend: false,
    trend_smoothing: 0.1,
    trend_for_activities: false,
  };

  let options = $state<Required<FoodTracker>>({ ...DEFAULTS });
  let users = $state<FoodTrackerUser[]>([]);
  let error = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    try {
      options = { ...DEFAULTS, ...(await api.foodTrackerGet()) };
      await loadUsers();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function loadUsers() {
    users = options.path ? await api.foodTrackerUsers(options.path) : [];
  }

  async function save(change: Partial<FoodTracker>) {
    const next = { ...options, ...change };
    try {
      await api.foodTrackerSet(next);
      options = next;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function choose() {
    const path = await chooseLocation("file", "Food tracker database", {
      name: "Food tracker database",
      extensions: ["sqlite", "sqlite3", "db"],
      current: options.path,
    });
    if (!path) return;
    await save({ path, user: null, enabled: true });
    try {
      await loadUsers();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function syncNow() {
    try {
      await api.foodTrackerSync();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const userLabel = (u: FoodTrackerUser) => `${u.name ?? u.id} (${u.weigh_ins} weigh-ins)`;
</script>

<h3>Food tracker</h3>
<p class="muted">
  Harrier reads weigh-ins from your food tracker's database and keeps them in step as it changes: one weight per day, the
  mean of that day's weigh-ins. Days with a weight entered another way keep it.
</p>
{#if error}<p class="error">{error}</p>{/if}
<div class="form">
  <label class="check">
    <input type="checkbox" checked={options.enabled} onchange={(e) => save({ enabled: (e.target as HTMLInputElement).checked })} />
    Read body measurements from a food tracker
  </label>
  <div class="row indent">
    <code class="grow">{options.path ?? "No database chosen"}</code>
    <button onclick={choose}>Choose…</button>
    <button onclick={syncNow} disabled={!options.enabled || !options.path} title="Read the database now">Read now</button>
  </div>
  {#if users.length > 1 || options.user}
    <label class="check indent">
      Whose weight
      <select value={options.user ?? ""} onchange={(e) => save({ user: (e.target as HTMLSelectElement).value || null })}>
        <option value="">Choose a user</option>
        {#each users as u (u.id)}
          <option value={u.id}>{userLabel(u)}</option>
        {/each}
      </select>
    </label>
  {/if}
  <label class="check" title="An exponentially weighted average of the daily weights, worked out as the tracker does, which evens out day-to-day swings">
    <input type="checkbox" checked={options.trend} onchange={(e) => save({ trend: (e.target as HTMLInputElement).checked })} />
    Also bring in the trend weight
  </label>
  {#if options.trend}
    <label class="check indent" title="How far the trend moves towards each day's weight: 0.1 is a tenth of the way. Days without a weigh-in keep the trend; match your tracker's setting">
      Smoothing
      <input
        class="smoothing"
        type="number"
        min="0.01"
        max="1"
        step="0.01"
        value={options.trend_smoothing}
        onchange={(e) => {
          const v = Number((e.target as HTMLInputElement).value);
          if (v > 0 && v <= 1) save({ trend_smoothing: v });
        }}
      />
    </label>
    <label class="check indent" title="For W/kg and other per-kg metrics; an activity's own weight still wins, and scale weight fills in where there is no trend yet">
      <input
        type="checkbox"
        checked={options.trend_for_activities}
        onchange={(e) => save({ trend_for_activities: (e.target as HTMLInputElement).checked })}
      />
      Use the trend weight as activities' weight
    </label>
    <p class="muted indent note">
      To draw the trend weight on a weight chart instead of the rolling average, edit the chart's tile and set Line to
      Trend weight.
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
  .smoothing {
    width: 5em;
  }
  .note {
    margin: 0;
  }
</style>
