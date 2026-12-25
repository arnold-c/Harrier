<script lang="ts">
  // The library's athletes: which one this window shows, adding, renaming
  // and removing them, and catching every athlete up at once rather than
  // each as a window opens them.
  import { recomputeEveryAthlete } from "../../state/athletes";
  import AthleteSwitcher from "../athlete/AthleteSwitcher.svelte";
</script>

<h3>Athletes</h3>
<p class="muted">
  Each athlete has their own activities, profile, plans and pages, and their own watched folders, food tracker, Garmin Connect sync, bike
  maintenance link and calendar feed. Units, appearance, sports, matching, chart scripts and backups are the library's. Each window (or browser
  tab of a server's library) shows one athlete; switch from here, the Athlete tab or the Athlete menu.
</p>
<div class="fields">
  <div class="field">Showing <AthleteSwitcher /></div>
  <label>Catch up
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
</div>

<style>
  .stack {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
