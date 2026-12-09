<script lang="ts">
  // A section's last error or confirmation.
  import type { Feedback } from "./feedback.svelte";

  let { feedback }: { feedback: Feedback } = $props();
</script>

{#if feedback.error}<p class="error">{feedback.error}</p>{/if}
{#if feedback.message}<p class="muted">{feedback.message}</p>{/if}
