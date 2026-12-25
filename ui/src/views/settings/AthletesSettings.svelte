<script lang="ts">
  // The athlete chosen in the sidebar: adding, renaming and removing
  // athletes, their profile, and the work on their activities (metrics,
  // the duplicate scan). Every tab of this group is that athlete's.
  import { athleteSettingsOpen } from "../../app/athlete";
  import { scanDuplicatesDialog } from "../../app/import";
  import { currentAthlete } from "../../state/athletes";
  import AthleteSwitcher from "../athlete/AthleteSwitcher.svelte";
  import MetricsRecompute from "./MetricsRecompute.svelte";
</script>

<h3>{$currentAthlete?.name ?? "Athlete"}</h3>
<p class="muted">
  The tabs under Athlete are the athlete chosen there: their watched folders, Garmin Connect sync and food tracker, equipment and bike
  maintenance link, pages, planner and calendar feed. The tabs under Shared are the same for every athlete. Each window (or browser tab of a
  server's library) shows one athlete; choosing another here shows theirs, as the Athlete menu and the Athlete tab do.
</p>
<div class="fields">
  <div class="field">Athletes <AthleteSwitcher choose={false} /></div>
  <label>Profile
    <span class="row">
      <button onclick={() => athleteSettingsOpen.set(true)} title="Sex, birth year, height, weight and which zones each sport uses first">
        Athlete settings…
      </button>
    </span>
  </label>
  <div class="field">Metrics <MetricsRecompute /></div>
  <label>Duplicates
    <span class="row">
      <button onclick={scanDuplicatesDialog} title="Look for sessions recorded twice, by the matching tolerances in Import matching (also in the File menu)">
        Scan for duplicates…
      </button>
    </span>
  </label>
</div>
