<script lang="ts">
  // Merges in turn, such as the labelled groups of an import review. Each
  // step is worked out when its turn comes, skipping those that need an
  // activity an earlier merge removed.
  import { get } from "svelte/store";
  import { untrack } from "svelte";
  import { closeFullScreen, nextMergeStep, staged } from "../../app/review";
  import type { MergeStep } from "../../app/review";
  import MergeView from "./MergeView.svelte";

  let { queue }: { queue: MergeStep[] } = $props();
  /** Activities the merges so far removed. */
  const removed = new Set<number>();
  let current = $state(untrack(() => nextMergeStep(queue, 0, get(staged), removed)));

  $effect(() => {
    if (current === null) closeFullScreen();
  });

  function next(gone: number[] = []) {
    for (const id of gone) removed.add(id);
    current = nextMergeStep(queue, (current?.index ?? queue.length) + 1, get(staged), removed);
  }
</script>

{#if current}
  {#key current.index}
    <MergeView request={current.request} position={current.index + 1} total={queue.length} ondone={next} onexit={closeFullScreen} />
  {/key}
{/if}
