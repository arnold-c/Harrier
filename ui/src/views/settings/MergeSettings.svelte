<script lang="ts">
  // What a merge does with the library activities it combines.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let mergeDeletes = $state(false);

  onMount(async () => {
    if (inTauri()) mergeDeletes = (await api.settingsGet("merge_delete_sources")) === true;
  });
</script>

<h3>Merging</h3>
<p class="muted">
  Merge activities from an activity's Merge… button or the import review. New activities from the review are always
  replaced by the merge; this sets what happens to activities already in the library (you can change it for each merge).
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Library activities merged
    <select
      value={mergeDeletes ? "delete" : "keep"}
      onchange={(e) => {
        mergeDeletes = (e.target as HTMLSelectElement).value === "delete";
        feedback.run(() => api.settingsSet("merge_delete_sources", mergeDeletes), "Saved.");
      }}
    >
      <option value="keep">Kept as copies for me to delete</option>
      <option value="delete">Deleted</option>
    </select>
  </label>
</div>
