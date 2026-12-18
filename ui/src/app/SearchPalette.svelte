<script lang="ts">
  // ⌘K search over activities, matched as the activity list's plain text
  // search does (name, notes, workout code, sub-sport, keywords, places and
  // group names), and day notes.
  import { api, errorMessage } from "../api/client";
  import type { SearchHit } from "../api/client";
  import { escapeClose } from "../lib/escape";

  let { onclose, onactivity, onday }: {
    onclose: () => void;
    onactivity: (id: number) => void;
    onday: (date: string) => void;
  } = $props();

  let text = $state("");
  let hits = $state<SearchHit[]>([]);
  let error = $state<string | null>(null);
  let active = $state(0);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function run() {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        hits = text.trim() ? await api.search(text) : [];
        active = 0;
        error = null;
      } catch (e) {
        error = errorMessage(e);
      }
    }, 150);
  }

  function choose(h: SearchHit) {
    if (h.activity_id !== null) onactivity(h.activity_id);
    else onday(h.date);
    onclose();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "ArrowDown") active = Math.min(active + 1, hits.length - 1);
    else if (e.key === "ArrowUp") active = Math.max(active - 1, 0);
    else if (e.key === "Enter" && hits[active]) choose(hits[active]);
  }

  /** Renders FTS snippet markers `[match]` as bold. */
  function parts(snippet: string): { text: string; bold: boolean }[] {
    return snippet.split(/(\[[^\]]*\])/).map((p) => ({ text: p.replace(/^\[|\]$/g, ""), bold: p.startsWith("[") }));
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="modal-backdrop" use:escapeClose={onclose} onclick={onclose}>
  <div class="modal palette" onclick={(e) => e.stopPropagation()}>
    <!-- svelte-ignore a11y_autofocus -->
    <input autofocus placeholder="Search activities, places, workouts and notes…" bind:value={text} oninput={run} onkeydown={keydown} />
    {#if error}<p class="error">{error}</p>{/if}
    <ul>
      {#each hits as h, i (h.kind + (h.activity_id ?? h.date))}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <li class:active={i === active} onclick={() => choose(h)}>
          <div class="row"><strong class="grow">{h.title}</strong><span class="muted">{h.date}</span></div>
          <div class="muted">
            {#each parts(h.snippet) as p, j (j)}{#if p.bold}<b>{p.text}</b>{:else}{p.text}{/if}{/each}
          </div>
        </li>
      {/each}
    </ul>
  </div>
</div>

<style>
  .palette {
    width: 560px;
  }
  input {
    width: 100%;
    font-size: calc(15px * var(--font-scale, 1));
    padding: 6px 8px;
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 8px 0 0;
  }
  li {
    padding: 6px 8px;
    border-radius: 6px;
    cursor: pointer;
  }
  li.active,
  li:hover {
    background: var(--panel-2);
  }
</style>
