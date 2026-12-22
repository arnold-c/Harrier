<script lang="ts">
  // ⌘K palette: the actions something on screen can run (which include
  // every menu bar item), then activities, matched as the activity list's
  // plain text search does (name, notes, workout code, sub-sport,
  // keywords, places and group names), and day notes. Starting the query
  // with ">" searches the actions alone, letting letters be skipped.
  import { tick } from "svelte";
  import { api, errorMessage } from "../api/client";
  import type { SearchHit } from "../api/client";
  import { escapeClose } from "../lib/escape";
  import { formatChord } from "../lib/keys";
  import { bindings, matchActions, runAction } from "./actions";
  import type { ActionDef } from "./actions";

  let { onclose, onactivity, onday }: {
    onclose: () => void;
    onactivity: (id: number) => void;
    onday: (date: string) => void;
  } = $props();

  /** Actions shown above the search hits, unless only actions are searched. */
  const MIXED_ACTIONS = 5;

  type Item = { kind: "action"; action: ActionDef } | { kind: "hit"; hit: SearchHit };

  let text = $state("");
  let hits = $state<SearchHit[]>([]);
  let error = $state<string | null>(null);
  let active = $state(0);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const actionsOnly = $derived(text.startsWith(">"));
  const query = $derived(actionsOnly ? text.slice(1) : text);
  const actions = $derived(matchActions(query, actionsOnly).slice(0, actionsOnly ? undefined : MIXED_ACTIONS));
  const items = $derived<Item[]>([
    ...actions.map((action) => ({ kind: "action" as const, action })),
    ...(actionsOnly ? [] : hits.map((hit) => ({ kind: "hit" as const, hit }))),
  ]);

  function run() {
    active = 0;
    clearTimeout(timer);
    timer = setTimeout(async () => {
      try {
        hits = query.trim() && !actionsOnly ? await api.search(query) : [];
        active = Math.min(active, Math.max(items.length - 1, 0));
        error = null;
      } catch (e) {
        error = errorMessage(e);
      }
    }, 150);
  }

  function choose(item: Item) {
    onclose();
    if (item.kind === "action") {
      // Once the palette is gone, so focus and popups go where the action puts them.
      const id = item.action.id;
      tick().then(() => runAction(id));
    } else if (item.hit.activity_id !== null) onactivity(item.hit.activity_id);
    else onday(item.hit.date);
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "ArrowDown") active = Math.max(Math.min(active + 1, items.length - 1), 0);
    else if (e.key === "ArrowUp") active = Math.max(active - 1, 0);
    else if (e.key === "Enter" && items[active]) choose(items[active]);
    else return;
    e.preventDefault();
  }

  function itemKey(item: Item): string {
    return item.kind === "action" ? `action:${item.action.id}` : item.hit.kind + (item.hit.activity_id ?? item.hit.date);
  }

  /** Renders FTS snippet markers `[match]` as bold. */
  function parts(snippet: string): { text: string; bold: boolean }[] {
    return snippet.split(/(\[[^\]]*\])/).map((p) => ({ text: p.replace(/^\[|\]$/g, ""), bold: p.startsWith("[") }));
  }

  function scrollIntoView(node: HTMLElement, on: boolean) {
    const update = (on: boolean) => on && node.scrollIntoView({ block: "nearest" });
    update(on);
    return { update };
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="modal-backdrop" use:escapeClose={onclose} onclick={onclose}>
  <div class="modal palette" onclick={(e) => e.stopPropagation()}>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      autofocus
      placeholder="Search activities, notes and commands… (> for commands only)"
      bind:value={text}
      oninput={run}
      onkeydown={keydown}
    />
    {#if error}<p class="error">{error}</p>{/if}
    <ul>
      {#each items as item, i (itemKey(item))}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <li class:active={i === active} use:scrollIntoView={i === active} onclick={() => choose(item)}>
          {#if item.kind === "action"}
            {@const chord = $bindings[item.action.id]?.[0]}
            <div class="row">
              <span class="grow">{item.action.label}</span>
              {#if chord}<kbd>{formatChord(chord)}</kbd>{/if}
              <span class="muted">{item.action.group}</span>
            </div>
          {:else}
            <div class="row"><strong class="grow">{item.hit.title}</strong><span class="muted">{item.hit.date}</span></div>
            <div class="muted">
              {#each parts(item.hit.snippet) as p, j (j)}{#if p.bold}<b>{p.text}</b>{:else}{p.text}{/if}{/each}
            </div>
          {/if}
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
    max-height: 60vh;
    overflow-y: auto;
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
  kbd {
    font-family: inherit;
    font-size: 0.9em;
    color: var(--muted);
  }
</style>
