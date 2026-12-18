<script lang="ts">
  // Keyboard shortcuts: every action with its chords, conflict detection when
  // recording/resetting, a grouped Conflicts view, and filtering by pressed keybind.
  import { onDestroy } from "svelte";
  import { errorMessage } from "../../api/client";
  import {
    ACTIONS,
    DEFAULT_BINDINGS,
    GROUPS,
    actionGroup,
    actionLabel,
    addChord,
    assign,
    bindings,
    clashesFor,
    findConflicts,
    isDefault,
    saveBindings,
    setRecording,
    unassign,
  } from "../../app/actions";
  import type { Bindings } from "../../app/actions";
  import { SYSTEM_CHORDS, chordOf, formatChord } from "../../lib/keys";

  type RecordingTarget = { id: string; replaceChord?: string };
  type PendingConflict = {
    targetId: string;
    chord: string;
    otherIds: string[];
    replaceChord?: string;
  };

  let filter = $state("");
  let chordFilter = $state<string | null>(null);
  let listeningForFilter = $state(false);
  let showConflicts = $state(false);
  let recording = $state<RecordingTarget | null>(null);
  let pendingConflict = $state<PendingConflict | null>(null);
  let conflictEl = $state<HTMLElement>();
  let notice = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => setRecording(recording !== null || listeningForFilter));
  $effect(() => {
    if (pendingConflict && conflictEl) {
      conflictEl.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  });
  onDestroy(() => setRecording(false));

  const conflicts = $derived(findConflicts($bindings));
  const conflictMap = $derived(new Map(conflicts.map((c) => [c.chord, c])));

  const filteredActions = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return ACTIONS.filter((a) => {
      if (chordFilter !== null && !($bindings[a.id] ?? []).includes(chordFilter)) return false;
      if (!q) return true;
      return (
        a.label.toLowerCase().includes(q) ||
        a.group.toLowerCase().includes(q) ||
        ($bindings[a.id] ?? []).some((c) => formatChord(c).toLowerCase().includes(q))
      );
    });
  });

  const groups = $derived(
    GROUPS.map((g) => ({ name: g, actions: filteredActions.filter((a) => a.group === g) })).filter((g) => g.actions.length),
  );

  function save(next: Bindings) {
    saveBindings(next).catch((e) => (error = errorMessage(e)));
  }

  function startRecording(id: string, replaceChord?: string) {
    listeningForFilter = false;
    pendingConflict = null;
    notice = null;
    recording = { id, replaceChord };
  }

  function startKeyFilter() {
    recording = null;
    pendingConflict = null;
    notice = null;
    listeningForFilter = true;
  }

  function toggleConflicts() {
    recording = null;
    listeningForFilter = false;
    pendingConflict = null;
    showConflicts = !showConflicts;
    if (showConflicts) chordFilter = null;
  }

  function resetAction(id: string) {
    const defaults = DEFAULT_BINDINGS[id] ?? [];
    for (const chord of defaults) {
      const others = clashesFor($bindings, chord, id);
      if (others.length > 0) {
        pendingConflict = { targetId: id, chord, otherIds: others };
        notice = null;
        return;
      }
    }
    pendingConflict = null;
    notice = null;
    save({ ...$bindings, [id]: defaults });
  }

  function resolveMove(rebindOther: boolean) {
    const c = pendingConflict;
    if (!c) return;
    let next = c.replaceChord ? unassign($bindings, c.targetId, c.replaceChord) : $bindings;
    next = assign(next, c.targetId, c.chord);
    save(next);
    pendingConflict = null;
    if (rebindOther && c.otherIds.length === 1) {
      const other = c.otherIds[0];
      notice = `Moved ${formatChord(c.chord)} to “${actionLabel(c.targetId)}”. Press a new shortcut for “${actionLabel(other)}” (Esc to leave unbound).`;
      recording = { id: other };
    } else {
      notice = `Moved ${formatChord(c.chord)} to “${actionLabel(c.targetId)}” (removed from ${c.otherIds.map((x) => `“${actionLabel(x)}”`).join(", ")}).`;
    }
  }

  function resolveKeepBoth() {
    const c = pendingConflict;
    if (!c) return;
    let next = c.replaceChord ? unassign($bindings, c.targetId, c.replaceChord) : $bindings;
    next = addChord(next, c.targetId, c.chord);
    save(next);
    pendingConflict = null;
    notice = `Added ${formatChord(c.chord)} to “${actionLabel(c.targetId)}” — still conflicts with ${c.otherIds.map((x) => `“${actionLabel(x)}”`).join(", ")}.`;
  }

  function resolvePickAnother() {
    const c = pendingConflict;
    if (!c) return;
    pendingConflict = null;
    recording = { id: c.targetId, replaceChord: c.replaceChord };
  }

  function onKeyCapture(e: KeyboardEvent) {
    if (!recording && !listeningForFilter) return;
    e.preventDefault();
    e.stopPropagation();
    const chord = chordOf(e);
    if (!chord) return;

    if (listeningForFilter) {
      listeningForFilter = false;
      if (chord === "Escape") return;
      chordFilter = chord;
      showConflicts = false;
      pendingConflict = null;
      notice = null;
      return;
    }

    const target = recording!;
    recording = null;
    if (chord === "Escape") return;
    if (SYSTEM_CHORDS[chord]) {
      notice = `${formatChord(chord)} is reserved for “${SYSTEM_CHORDS[chord]}” in the menu bar — choose another shortcut.`;
      return;
    }

    const others = clashesFor($bindings, chord, target.id);
    if (others.length > 0) {
      pendingConflict = { targetId: target.id, chord, otherIds: others, replaceChord: target.replaceChord };
      notice = null;
      return;
    }

    let next = target.replaceChord ? unassign($bindings, target.id, target.replaceChord) : $bindings;
    next = addChord(next, target.id, chord);
    save(next);
    notice = null;
  }

  function conflictTooltip(chord: string, currentId: string): string {
    const parts: string[] = [];
    const others = clashesFor($bindings, chord, currentId).map(actionLabel);
    if (others.length > 0) parts.push(`Conflicts with: ${others.join(", ")}`);
    if (SYSTEM_CHORDS[chord]) parts.push(`Conflicts with macOS menu: ${SYSTEM_CHORDS[chord]}`);
    return parts.join(" · ");
  }
</script>

<svelte:window onkeydowncapture={onKeyCapture} />

<div class="row toolbar">
  <h3 class="grow">Keyboard shortcuts</h3>
  <input type="search" placeholder="Filter by action…" bind:value={filter} />
  {#if listeningForFilter}
    <button class="recording" onclick={() => (listeningForFilter = false)}>Press keybind… (Esc)</button>
  {:else if chordFilter !== null}
    <span class="key-filter-pill">
      <button onclick={startKeyFilter} title="Click and press another shortcut to filter by it">
        Keybind: <kbd>{formatChord(chordFilter)}</kbd>
      </button>
      <button class="mini" onclick={() => (chordFilter = null)} title="Clear keybind filter">✕</button>
    </span>
  {:else}
    <button onclick={startKeyFilter} title="Press a key combination to search for all actions bound to it">
      Filter by keybind…
    </button>
  {/if}
  <button
    class:has-conflicts={conflicts.length > 0}
    class:active-toggle={showConflicts}
    onclick={toggleConflicts}
    title="Show all conflicting shortcuts grouped by keybind"
  >
    Conflicts{conflicts.length > 0 ? ` (${conflicts.length})` : ""}
  </button>
  <button
    onclick={() => {
      pendingConflict = null;
      notice = null;
      save(DEFAULT_BINDINGS);
    }}
    title="Restore every default shortcut"
  >
    Reset all
  </button>
</div>

<p class="muted">
  Choose ＋, then press the keys (Esc cancels). Shortcuts without ⌘ or ⌃ do nothing while you type in a field. Page actions act on the
  pages of the tab you are on. Actions that only work on different tabs, such as Activities and Overview, can share a shortcut.
</p>

{#if error}<p class="error">{error}</p>{/if}
{#if notice}<p class="muted">{notice}</p>{/if}

{#if pendingConflict}
  {@const c = pendingConflict}
  <div class="conflict-prompt" role="alert" bind:this={conflictEl}>
    <div class="row">
      <strong>Shortcut conflict for <kbd class="conflict-kbd">{formatChord(c.chord)}</kbd></strong>
      <span class="grow"></span>
      <button class="mini" onclick={() => (pendingConflict = null)}>Cancel</button>
    </div>
    <p class="conflict-pair">
      <b>{actionLabel(c.targetId)}</b>
      <span class="muted">({actionGroup(c.targetId)})</span>
      ↔
      {#each c.otherIds as oid, i (oid)}
        {#if i > 0}, {/if}<b>{actionLabel(oid)}</b> <span class="muted">({actionGroup(oid)})</span>
      {/each}
    </p>
    <p class="muted">
      {formatChord(c.chord)} is already assigned. Choose which action keeps it, or change one of them so they don't conflict.
    </p>
    <div class="row conflict-actions">
      <button class="primary" onclick={() => resolveMove(false)}>
        Move {formatChord(c.chord)} to “{actionLabel(c.targetId)}”
      </button>
      {#if c.otherIds.length === 1}
        <button onclick={() => resolveMove(true)}>
          Move here &amp; change “{actionLabel(c.otherIds[0])}”…
        </button>
      {/if}
      <button onclick={resolvePickAnother}>
        Change “{actionLabel(c.targetId)}” instead…
      </button>
      <button onclick={resolveKeepBoth} title="Allow both actions to share this shortcut (shows in Conflicts)">
        Keep both
      </button>
    </div>
  </div>
{/if}

{#if showConflicts}
  <div class="conflicts-view">
    <div class="row">
      <h4 class="grow">
        Conflicting shortcuts ({conflicts.length})
      </h4>
      <button class="mini" onclick={() => (showConflicts = false)}>Show all shortcuts</button>
    </div>
    {#if conflicts.length === 0}
      <p class="muted empty-state">No conflicting shortcuts found.</p>
    {:else}
      <p class="muted">
        Grouped by keybind. When actions that work on the same tab share a shortcut, only the first one in the list runs.
      </p>
      {#each conflicts as conf (conf.chord)}
        <div class="conflict-group">
          <div class="row conflict-group-head">
            <kbd class="conflict-kbd">{formatChord(conf.chord)}</kbd>
            <span class="muted">
              {#if conf.systemAction}
                Conflicts with macOS menu “{conf.systemAction}”
                {#if conf.actionIds.length > 1} · {conf.actionIds.length} actions{/if}
              {:else}
                {conf.actionIds.length} conflicting actions
              {/if}
            </span>
          </div>
          <table>
            <tbody>
              {#each conf.actionIds as id (id)}
                <tr>
                  <td>
                    <b>{actionLabel(id)}</b>
                    {#if actionGroup(id)}<span class="muted"> · {actionGroup(id)}</span>{/if}
                  </td>
                  <td class="conflict-row-actions">
                    {#if recording?.id === id}
                      <button class="mini recording" onclick={() => (recording = null)}>Press new keys…</button>
                    {:else}
                      {#if !conf.systemAction && conf.actionIds.length > 1}
                        <button
                          class="mini primary"
                          onclick={() => {
                            pendingConflict = null;
                            save(assign($bindings, id, conf.chord));
                          }}
                          title="Keep this shortcut only here and remove it from the conflicting action(s)"
                        >
                          Keep only here
                        </button>
                      {/if}
                      <button
                        class="mini"
                        onclick={() => startRecording(id, conf.chord)}
                        title="Record a replacement shortcut for this action"
                      >
                        Change…
                      </button>
                      <button
                        class="mini danger"
                        onclick={() => save(unassign($bindings, id, conf.chord))}
                        title="Remove this shortcut from this action"
                      >
                        Remove
                      </button>
                    {/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/each}
    {/if}
  </div>
{:else}
  {#if chordFilter !== null}
    {@const clashing = conflictMap.has(chordFilter)}
    <div class="filter-banner row" class:filter-conflict={clashing}>
      <span class="grow">
        {#if filteredActions.length === 0}
          No actions are bound to <kbd>{formatChord(chordFilter)}</kbd>.
          {#if SYSTEM_CHORDS[chordFilter]}
            <span class="muted"> (Reserved for “{SYSTEM_CHORDS[chordFilter]}” in the menu bar.)</span>
          {/if}
        {:else if filteredActions.length === 1}
          1 action is bound to <kbd>{formatChord(chordFilter)}</kbd>.
        {:else if clashing}
          ⚠ {filteredActions.length} actions are bound to <kbd class="conflict-kbd">{formatChord(chordFilter)}</kbd> (conflicting).
        {:else}
          {filteredActions.length} actions on different tabs are bound to <kbd>{formatChord(chordFilter)}</kbd>.
        {/if}
      </span>
      <button class="mini" onclick={startKeyFilter}>Try another keybind…</button>
      <button class="mini" onclick={() => (chordFilter = null)}>Clear</button>
    </div>
  {/if}

  {#if groups.length === 0 && chordFilter === null}
    <p class="muted empty-state">No shortcuts match “{filter.trim()}”.</p>
  {:else if groups.length > 0}
    <table>
      {#each groups as g (g.name)}
        <tbody>
          <tr><th colspan="3">{g.name}</th></tr>
          {#each g.actions as a (a.id)}
            <tr>
              <td>{a.label}</td>
              <td class="chords">
                {#each $bindings[a.id] ?? [] as c (c)}
                  {@const tip = conflictTooltip(c, a.id)}
                  <span class="chord">
                    <kbd class:conflict-kbd={!!tip} title={tip || undefined}>{formatChord(c)}</kbd><button
                      class="mini"
                      onclick={() => save(unassign($bindings, a.id, c))}
                      title="Remove">✕</button
                    >
                  </span>
                {/each}
                {#if recording?.id === a.id}
                  <button class="mini recording" onclick={() => (recording = null)}>Press keys…</button>
                {:else}
                  <button
                    class="mini"
                    onclick={() => startRecording(a.id)}
                    title="Add a shortcut">＋</button
                  >
                {/if}
              </td>
              <td class="reset">
                {#if !isDefault($bindings, a.id)}
                  <button
                    class="mini"
                    onclick={() => resetAction(a.id)}
                    title={a.keys.length ? `Default: ${a.keys.map(formatChord).join(" ")}` : "Default: none"}
                  >
                    Reset
                  </button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      {/each}
    </table>
  {/if}
{/if}

<style>
  .toolbar {
    flex-wrap: wrap;
    gap: 6px;
  }
  h3 {
    margin: 4px 0 8px;
  }
  h4 {
    margin: 4px 0;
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
  kbd.conflict-kbd {
    border-color: var(--danger);
    color: var(--danger);
    font-weight: 600;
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
  .has-conflicts {
    border-color: var(--danger);
    color: var(--danger);
    font-weight: 600;
  }
  .active-toggle {
    background: var(--selection);
    border-color: var(--accent);
  }
  .key-filter-pill {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .conflict-prompt {
    border: 1px solid var(--danger);
    background: color-mix(in srgb, var(--danger) 8%, var(--panel));
    border-radius: 8px;
    padding: 10px 12px;
    margin: 8px 0 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .conflict-prompt p {
    margin: 0;
  }
  .conflict-pair {
    font-size: calc(13px * var(--font-scale, 1));
  }
  .conflict-actions {
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 2px;
  }
  .conflicts-view {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-top: 8px;
  }
  .conflict-group {
    border: 1px solid var(--border);
    border-left: 3px solid var(--danger);
    border-radius: 6px;
    padding: 8px 10px;
    background: var(--panel-2);
  }
  .conflict-group-head {
    margin-bottom: 6px;
  }
  .conflict-row-actions {
    text-align: right;
    white-space: nowrap;
    display: flex;
    justify-content: flex-end;
    gap: 4px;
  }
  .filter-banner {
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel-2);
    margin: 6px 0 8px;
  }
  .filter-banner.filter-conflict {
    border-color: var(--danger);
    background: color-mix(in srgb, var(--danger) 8%, var(--panel));
  }
  .empty-state {
    padding: 12px 0;
  }
</style>
