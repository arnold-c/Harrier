<script lang="ts">
  // Which athlete this window shows, and adding, renaming and removing
  // athletes. Switching reloads the window on the athlete chosen (see
  // state/athletes.ts); the Athlete menu switches too. Without `choose`,
  // in Settings, whose sidebar chooses and adds athletes and whose Profile
  // names them, it only removes.
  import { errorMessage } from "../../api/client";
  import { askConfirm, askText } from "../../lib/ask";
  import { athletes, currentAthlete, deleteAthlete, newAthleteDialog, renameAthlete, switchAthlete } from "../../state/athletes";

  let { choose = true }: { choose?: boolean } = $props();

  let error = $state<string | null>(null);

  async function run(f: () => Promise<void>) {
    try {
      error = null;
      await f();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function rename() {
    const a = $currentAthlete;
    if (!a) return;
    const name = await askText("Rename athlete", a.name);
    if (name?.trim() && name.trim() !== a.name) await run(() => renameAthlete(a.id, name));
  }

  async function remove() {
    const a = $currentAthlete;
    if (!a) return;
    const sure = await askConfirm(
      `Remove ${a.name} and everything that is theirs: activities, profile, plans and pages? Back up first to keep a copy.`,
      { action: "Remove", danger: true },
    );
    if (sure) await run(() => deleteAthlete(a.id));
  }
</script>

<div class="row switcher">
  {#if choose}
    <label class="row" title="The athlete this window shows">
      <span class="muted">Athlete</span>
      <select value={$currentAthlete?.id} onchange={(e) => switchAthlete(Number((e.target as HTMLSelectElement).value))}>
        {#each $athletes as a (a.id)}
          <option value={a.id}>{a.name}</option>
        {/each}
      </select>
    </label>
  {/if}
  {#if choose}
    <button type="button" onclick={() => newAthleteDialog()} title="Add an athlete and switch to them">New…</button>
    <button type="button" onclick={rename} disabled={!$currentAthlete}>Rename…</button>
  {/if}
  <button type="button" class="danger" onclick={remove} disabled={$athletes.length < 2} title={$athletes.length < 2 ? "The library's only athlete stays" : ""}>
    Remove…
  </button>
  {#if error}<span class="error">{error}</span>{/if}
</div>

<style>
  .switcher {
    flex-wrap: wrap;
  }
  select {
    min-width: 10em;
  }
</style>
