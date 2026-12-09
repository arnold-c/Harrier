<script lang="ts">
  // The library: where it is, recomputing metrics, and backups.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import { exportLibraryDialog } from "../../app/library";
  import { askConfirm } from "../../lib/ask";
  import { pickFolder } from "../../lib/dialog";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let location = $state("");

  onMount(async () => {
    if (inTauri()) location = await api.libraryLocation();
  });

  async function moveLibrary() {
    const f = await pickFolder("Choose the library folder (an existing library or an empty folder)");
    if (f && (await askConfirm(`Switch to the library in ${f}? Harrier will restart.`, { action: "Switch" }))) await feedback.run(() => api.setLibraryLocation(f));
  }

  async function restore() {
    const f = await pickFolder("Choose a backup folder to restore");
    if (f && (await askConfirm("Replace the current library with this backup? Harrier will restart.", { action: "Restore", danger: true }))) await feedback.run(() => api.restoreLibrary(f));
  }
</script>

<h3>Library</h3>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Location <span class="row"><code class="grow">{location}</code><button onclick={moveLibrary}>Change…</button></span></label>
  <label>Metrics <span class="row"><button onclick={() => feedback.run(() => api.recomputeMetrics(), "Recomputing in the background.")}>Recompute stale metrics</button></span></label>
  <label>Backup
    <span class="row">
      <button onclick={exportLibraryDialog}>Export library…</button>
      <button onclick={restore}>Restore from backup…</button>
    </span>
  </label>
</div>
