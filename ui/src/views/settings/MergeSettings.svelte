<script lang="ts">
  // What a merge does with the activities it combines, and what deleting a
  // merged activity does with those it kept hidden.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { MergeSources } from "../../api/client";
  import { closeSettings } from "../../app/settings";
  import { MERGE_DELETE_PARTS_SETTING, MERGE_SOURCES_LABELS, MERGE_SOURCES_SETTING, parseMergeSources } from "../../lib/merge";
  import { activityStages, tab } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  const CHOICES: MergeSources[] = ["hide", "keep", "delete"];
  let sourcesHow = $state<MergeSources>("hide");
  let deleteParts = $state(true);

  onMount(async () => {
    if (!inTauri()) return;
    const [how, parts] = await Promise.all([api.settingsGet(MERGE_SOURCES_SETTING), api.settingsGet(MERGE_DELETE_PARTS_SETTING)]);
    sourcesHow = parseMergeSources(how);
    deleteParts = parts !== false;
  });

  /** Opens the activity list on the activities hidden for merges only. */
  function showHidden() {
    activityStages.set({ active: false, hidden: true });
    tab.set("activities");
    closeSettings();
  }
</script>

<h3>Merging</h3>
<p class="muted">
  Merge activities from an activity's Merge… button or the import review. This sets what happens to the activities merged
  (you can change it for each merge).
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Activities merged
    <select
      value={sourcesHow}
      onchange={(e) => {
        sourcesHow = (e.target as HTMLSelectElement).value as MergeSources;
        feedback.run(() => api.settingsSet(MERGE_SOURCES_SETTING, sourcesHow), "Saved.");
      }}
    >
      {#each CHOICES as c (c)}<option value={c}>{MERGE_SOURCES_LABELS[c]}</option>{/each}
    </select>
  </label>
  <label>Deleting a merged activity
    <select
      value={deleteParts ? "delete" : "restore"}
      onchange={(e) => {
        deleteParts = (e.target as HTMLSelectElement).value === "delete";
        feedback.run(() => api.settingsSet(MERGE_DELETE_PARTS_SETTING, deleteParts), "Saved.");
      }}
    >
      <option value="delete">Deletes the activities it hides too</option>
      <option value="restore">Puts the activities it hides back</option>
    </select>
  </label>
</div>
<p class="muted">
  Hidden activities stay out of the lists, training load and CP fits. A merged activity's Merged from button lists them
  and undoes the merge. Kept copies count twice until you delete them.
</p>
<button onclick={showHidden} title="List the activities hidden for merges in the Activities tab, to search and open them">
  Show hidden activities…
</button>
