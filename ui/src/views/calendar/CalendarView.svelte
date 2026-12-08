<script lang="ts">
  let { focus }: { focus: string | null } = $props();
</script>

<p class="muted" style="padding: 12px">Calendar {focus ?? ""}</p>
