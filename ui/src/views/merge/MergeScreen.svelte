<script lang="ts">
  // Merges in turn, such as the labelled groups of an import review.
  import { closeFullScreen } from "../../app/review";
  import type { MergeRequest } from "../../app/review";
  import MergeView from "./MergeView.svelte";

  let { queue }: { queue: MergeRequest[] } = $props();
  let index = $state(0);

  function next() {
    if (index + 1 < queue.length) index += 1;
    else closeFullScreen();
  }
</script>

{#key index}
  <MergeView request={queue[index]} position={index + 1} total={queue.length} ondone={next} onexit={closeFullScreen} />
{/key}
