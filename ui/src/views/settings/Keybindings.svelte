<script lang="ts">
  // Keyboard shortcuts: every action with its chords. Add a chord by
  // pressing it; one already in use moves here from its old action.
  import { onDestroy } from "svelte";
  import { errorMessage } from "../../api/client";
  import {
    ACTIONS,
    DEFAULT_BINDINGS,
    GROUPS,
    actionFor,
    actionLabel,
    assign,
    bindings,
    isDefault,
    saveBindings,
    setRecording,
    unassign,
  } from "../../app/actions";
  import type { Bindings } from "../../app/actions";
  import { SYSTEM_CHORDS, chordOf, formatChord } from "../../lib/keys";

  let filter = $state("");
  let recordingFor = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => setRecording(recordingFor !== null));
  onDestroy(() => setRecording(false));

  const groups = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const shown = ACTIONS.filter(
      (a) => !q || a.label.toLowerCase().includes(q) || a.group.toLowerCase().includes(q) || ($bindings[a.id] ?? []).some((c) => formatChord(c).toLowerCase().includes(q)),
    );
    return GROUPS.map((g) => ({ name: g, actions: shown.filter((a) => a.group === g) })).filter((g) => g.actions.length);
  });

  function save(next: Bindings) {
    saveBindings(next).catch((e) => (error = errorMessage(e)));
  }

  function record(e: KeyboardEvent) {
    const id = recordingFor;
    if (!id) return;
    e.preventDefault();
    e.stopPropagation();
    const chord = chordOf(e);
    if (!chord) return;
    recordingFor = null;
    if (chord === "Escape") return;
    if (SYSTEM_CHORDS[chord]) {
      notice = `${formatChord(chord)} is ${SYSTEM_CHORDS[chord]} in the menu bar.`;
      return;
    }
    const owner = actionFor($bindings, chord);
    notice = owner && owner !== id ? `${formatChord(chord)} moved from “${actionLabel(owner)}”.` : null;
    save(assign($bindings, id, chord));
  }
</script>

<svelte:window onkeydowncapture={record} />

<div class="row">
  <h3 class="grow">Keyboard shortcuts</h3>
  <input type="search" placeholder="Filter" bind:value={filter} />
  <button onclick={() => save(DEFAULT_BINDINGS)} title="Restore every default shortcut">Reset all</button>
</div>
<p class="muted">
  Choose ＋, then press the keys (Esc cancels). Shortcuts without ⌘ or ⌃ do nothing while you type in a field. Page actions act on the
  pages of the tab you are on.
</p>
{#if error}<p class="error">{error}</p>{/if}
{#if notice}<p class="muted">{notice}</p>{/if}

<table>
  {#each groups as g (g.name)}
    <tbody>
      <tr><th colspan="3">{g.name}</th></tr>
      {#each g.actions as a (a.id)}
        <tr>
          <td>{a.label}</td>
          <td class="chords">
            {#each $bindings[a.id] ?? [] as c (c)}
              <span class="chord">
                <kbd>{formatChord(c)}</kbd><button class="mini" onclick={() => save(unassign($bindings, a.id, c))} title="Remove">✕</button>
              </span>
            {/each}
            {#if recordingFor === a.id}
              <button class="mini recording" onclick={() => (recordingFor = null)}>Press keys…</button>
            {:else}
              <button
                class="mini"
                onclick={() => {
                  notice = null;
                  recordingFor = a.id;
                }}
                title="Add a shortcut">＋</button
              >
            {/if}
          </td>
          <td class="reset">
            {#if !isDefault($bindings, a.id)}
              <button class="mini" onclick={() => save({ ...$bindings, [a.id]: DEFAULT_BINDINGS[a.id] })} title={a.keys.length ? `Default: ${a.keys.map(formatChord).join(" ")}` : "Default: none"}>Reset</button>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  {/each}
</table>

<style>
  h3 {
    margin: 4px 0 8px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    padding: 10px 0 4px;
  }
  td {
    padding: 2px 4px 2px 0;
    border-top: 1px solid var(--border);
  }
  .chords {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .chord {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  kbd {
    font-family: inherit;
    padding: 1px 6px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--panel-2);
  }
  .mini {
    padding: 0 5px;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .recording {
    outline: 2px solid var(--accent);
  }
  .reset {
    width: 1%;
    white-space: nowrap;
  }
</style>
