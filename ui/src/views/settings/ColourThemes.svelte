<script lang="ts">
  // Colour themes: the built-in ones and the user's. A user makes a theme by
  // duplicating one and changing its colours, which show as they change
  // while the theme is in use, and can be undone while editing. The editor
  // has a sidebar, closed until asked for, showing a built-in theme's
  // colours read only to copy from. Below its colours, a separate section
  // colours data streams in every plot, map legend and chart script; fields
  // read from files (such as Stryd's) can be added by name. Themes are
  // shared as JSON.
  import type { StreamKey } from "../../api/bindings";
  import { PACE_KEYS, PLOT_CHANNELS, defaultStreamColour } from "../../charts/util";
  import StreamColours from "../../layout/StreamColours.svelte";
  import { withStreamColour } from "../../lib/stream-colours";
  import { appearance, deleteTheme, previewTheme, saveTheme, setAppearance, userThemes } from "../../lib/appearance";
  import { askConfirm, askText } from "../../lib/ask";
  import { canRedo, canUndo, record, redo, startHistory, undo } from "../../lib/undo";
  import type { History } from "../../lib/undo";
  import { chordOf, formatChord, isTextEntry } from "../../lib/keys";
  import { BUILTIN_THEMES, THEME_COLOURS, allThemes, copyTheme, isBuiltin, isColour, parseTheme, themeColours, themeStreams, toHex, withRgb } from "../../lib/themes";
  import type { ColourKey, ColourTheme } from "../../lib/themes";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  const themes = $derived(allThemes($userThemes));
  let editingId = $state<string | null>(null);
  const editing = $derived($userThemes.find((t) => t.id === editingId) ?? null);
  /** The edits made since the editor opened. */
  let history = $state.raw<History<ColourTheme> | null>(null);
  let sidebarOpen = $state(false);
  /** The built-in theme the sidebar shows, when picked; otherwise that of the edited theme's scheme. */
  let referenceId = $state<string | null>(null);
  const reference = $derived(
    BUILTIN_THEMES.find((t) => t.id === referenceId) ?? BUILTIN_THEMES.find((t) => t.scheme === editing?.scheme) ?? BUILTIN_THEMES[0],
  );
  const SWATCHES: ColourKey[] = ["bg", "panel", "fg", "accent", "ctl", "atl", "tsb"];
  /** A file field to give a colour in the edited theme. */
  let field = $state("");
  /** The plottable channels and paces, then any field the edited theme colours. */
  const BUILT_IN_STREAMS: readonly StreamKey[] = [...PLOT_CHANNELS, ...PACE_KEYS];
  const streamKeys = $derived<StreamKey[]>(
    editing ? [...BUILT_IN_STREAMS, ...Object.keys(themeStreams(editing)).filter((k) => !BUILT_IN_STREAMS.includes(k))] : [],
  );
  const UNDO = "Cmd+Z";
  const REDO = "Shift+Cmd+Z";

  const newId = () => `theme-${crypto.randomUUID()}`;

  function startEditing(theme: ColourTheme) {
    editingId = theme.id;
    history = startHistory(theme);
  }

  function stopEditing() {
    editingId = null;
    history = null;
  }

  /** Adds `theme` and uses it for its scheme, so its changes show. */
  async function add(theme: ColourTheme) {
    await saveTheme(theme);
    await setAppearance({ ...$appearance, [theme.scheme]: theme.id });
    startEditing(theme);
  }

  async function duplicate(from: ColourTheme) {
    const name = await askText("Name of the new theme", `${from.name} copy`);
    if (name?.trim()) await feedback.run(() => add(copyTheme(from, name.trim(), newId())));
  }

  async function importTheme() {
    const json = await askText("Paste a theme’s JSON");
    if (!json) return;
    await feedback.run(async () => {
      let theme: ColourTheme | null = null;
      try {
        theme = parseTheme(JSON.parse(json));
      } catch {
        // Reported below.
      }
      if (!theme) throw new Error("That is not a theme: it needs an id, a name, a scheme (light or dark) and colours.");
      await add({ ...theme, id: newId() });
    }, "Theme imported.");
  }

  function copyJson(theme: ColourTheme) {
    const json = JSON.stringify({ ...theme, colours: themeColours(theme) }, null, 2);
    feedback.run(() => navigator.clipboard.writeText(json), `Copied “${theme.name}” as JSON.`);
  }

  async function remove(theme: ColourTheme) {
    if (!(await askConfirm(`Delete the theme “${theme.name}”?`, { action: "Delete", danger: true }))) return;
    if (editingId === theme.id) stopEditing();
    await feedback.run(() => deleteTheme(theme.id));
  }

  /** Saves an edit to the theme being edited, so it can be undone. */
  function commit(next: ColourTheme) {
    if (history) history = record(history, next);
    feedback.run(() => saveTheme(next));
  }

  /** Undoes or redoes an edit. */
  function step(move: typeof undo) {
    if (!history) return;
    const next = move(history);
    if (next === history) return;
    history = next;
    feedback.run(() => saveTheme(next.present));
  }

  /** ⌘Z and ⇧⌘Z while editing, except in text fields, which undo their own typing. */
  function onKey(e: KeyboardEvent) {
    if (!history || e.defaultPrevented || isTextEntry(e.target)) return;
    const chord = chordOf(e);
    const move = chord === UNDO ? undo : chord === REDO ? redo : null;
    if (!move) return;
    e.preventDefault();
    step(move);
  }

  function rename(theme: ColourTheme, name: string) {
    if (name.trim()) commit({ ...theme, name: name.trim() });
  }

  const withColour = (theme: ColourTheme, key: ColourKey, value: string): ColourTheme => ({ ...theme, colours: { ...theme.colours, [key]: value } });
  const withStreams = (theme: ColourTheme, streams: Record<string, string>): ColourTheme => ({ ...theme, streams });

  function addField(theme: ColourTheme) {
    const key = field.trim();
    if (!key) return;
    field = "";
    commit(withStreams(theme, withStreamColour(themeStreams(theme), key, defaultStreamColour(key))));
  }

  function typed(theme: ColourTheme, key: ColourKey, value: string) {
    if (!isColour(value)) {
      feedback.error = `“${value}” is not a colour. Use a CSS colour such as #f4efe6 or rgba(0, 0, 0, 0.1).`;
      return;
    }
    commit(withColour(theme, key, value.trim()));
  }

  const read = (e: Event) => (e.target as HTMLInputElement).value;
  const selectAll = (e: Event) => (e.target as HTMLInputElement).select();
</script>

<svelte:window onkeydown={onKey} />

<div class="row"><h3 class="grow">Colour themes</h3><button onclick={importTheme} title="Add a theme from JSON someone shared">Import theme…</button></div>
<p class="muted">To make your own theme, duplicate one and change its colours, including those of data streams. A theme in use shows its changes as you make them.</p>
<FeedbackLine {feedback} />
<table>
  <tbody>
    {#each themes as t (t.id)}
      {@const colours = themeColours(t)}
      <tr class:editing={t.id === editingId}>
        <td class="grow">{t.name} <span class="muted">{t.scheme}{isBuiltin(t.id) ? ", built in" : ""}</span></td>
        <td>
          <span class="swatches" style:background={colours.bg} style:border-color={colours.border}>
            {#each SWATCHES as k (k)}<span class="swatch" style:background={colours[k]} title={k}></span>{/each}
          </span>
        </td>
        <td class="actions">
          {#if !isBuiltin(t.id)}
            <button onclick={() => (editingId === t.id ? stopEditing() : startEditing(t))}>{editingId === t.id ? "Done" : "Edit"}</button>
          {/if}
          <button onclick={() => duplicate(t)}>Duplicate</button>
          <button onclick={() => copyJson(t)} title="Copy as JSON to share">Copy JSON</button>
          {#if !isBuiltin(t.id)}<button class="danger" onclick={() => remove(t)}>Delete</button>{/if}
        </td>
      </tr>
    {/each}
  </tbody>
</table>

{#if editing}
  {@const colours = themeColours(editing)}
  <div class="editor">
    <section class="panel" aria-label={`Editing ${editing.name}`}>
      <div class="row">
        <label class="name grow">Name <input value={editing.name} onchange={(e) => rename(editing, read(e))} /></label>
        <button onclick={() => step(undo)} disabled={!history || !canUndo(history)} title={`Undo (${formatChord(UNDO)})`}>Undo</button>
        <button onclick={() => step(redo)} disabled={!history || !canRedo(history)} title={`Redo (${formatChord(REDO)})`}>Redo</button>
        <button onclick={() => (sidebarOpen = !sidebarOpen)} aria-expanded={sidebarOpen} aria-controls="builtin-colours" title="Show a built-in theme's colours, read only, to copy them">
          {sidebarOpen ? "Hide built-in colours ›" : "‹ Built-in colours"}
        </button>
      </div>
      <div class="colours">
        {#each THEME_COLOURS as c (c.key)}
          <label>
            <span>{c.label}</span>
            <input
              type="color"
              aria-label={`${c.label} colour`}
              value={toHex(colours[c.key])}
              oninput={(e) => previewTheme(withColour(editing, c.key, withRgb(colours[c.key], read(e))))}
              onchange={(e) => commit(withColour(editing, c.key, withRgb(colours[c.key], read(e))))}
            />
            <input class="code" aria-label={`${c.label} CSS colour`} value={colours[c.key]} onchange={(e) => typed(editing, c.key, read(e))} />
          </label>
        {/each}
      </div>
      <section class="streams" aria-label={`Stream colours of ${editing.name}`}>
        <h4>Stream colours</h4>
        <p class="muted">Used by every plot; a plot tile can colour its streams otherwise in its settings.</p>
        <StreamColours
          keys={streamKeys}
          value={themeStreams(editing)}
          fallback={defaultStreamColour}
          onchange={(next) => commit(withStreams(editing, next))}
          onpreview={(next) => previewTheme(withStreams(editing, next))}
        />
        <div class="row add">
          <span>Colour a field from files</span>
          <input aria-label="Field name" placeholder="e.g. stance_time" bind:value={field} onkeydown={(e) => e.key === "Enter" && addField(editing)} />
          <button onclick={() => addField(editing)} disabled={!field.trim()}>Add</button>
        </div>
      </section>
    </section>
    {#if sidebarOpen}
      {@const values = themeColours(reference)}
      <aside id="builtin-colours" class="sidebar" aria-label="Built-in colours">
        <label class="row">
          <span class="grow">Built-in theme</span>
          <select value={reference.id} onchange={(e) => (referenceId = (e.target as HTMLSelectElement).value)}>
            {#each BUILTIN_THEMES as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
          </select>
        </label>
        <p class="muted">Read only. Click a value to select it for copying.</p>
        {#each THEME_COLOURS as c (c.key)}
          <label class="reference">
            <span class="dot" style:background={values[c.key]}></span>
            <span>{c.label}</span>
            <input class="code" aria-label={`${c.label} CSS colour in ${reference.name}`} value={values[c.key]} readonly onfocus={selectAll} />
          </label>
        {/each}
      </aside>
    {/if}
  </div>
{/if}

<style>
  td.grow {
    width: 100%;
  }
  tr.editing td {
    background: var(--selection);
  }
  .actions {
    display: flex;
    gap: 4px;
    justify-content: flex-end;
  }
  .swatches {
    display: inline-flex;
    gap: 3px;
    padding: 3px 5px;
    border: 1px solid;
    border-radius: 5px;
  }
  .swatch {
    width: 12px;
    height: 12px;
    border-radius: 50%;
  }
  .editor {
    margin-top: 10px;
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .panel {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .sidebar {
    flex: 0 0 300px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding-left: 16px;
    border-left: 1px solid var(--border);
  }
  .sidebar p {
    margin: 0 0 4px;
  }
  .reference {
    display: grid;
    grid-template-columns: 14px 1fr 150px;
    gap: 6px;
    align-items: center;
  }
  .dot {
    width: 14px;
    height: 14px;
    box-sizing: border-box;
    border: 1px solid var(--border);
    border-radius: 50%;
  }
  .name input {
    margin-left: 8px;
    width: 240px;
  }
  .colours {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(330px, 1fr));
    gap: 6px 16px;
  }
  .colours label {
    display: grid;
    grid-template-columns: 1fr 36px 170px;
    gap: 6px;
    align-items: center;
  }
  input[type="color"] {
    width: 36px;
    height: 24px;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: none;
  }
  .streams {
    margin-top: 8px;
    padding-top: 8px;
    border-top: 1px solid var(--border);
  }
  .streams h4 {
    margin: 0 0 4px;
  }
  .streams p {
    margin: 0 0 6px;
  }
  .add {
    gap: 6px;
    align-items: center;
    margin-top: 8px;
  }
  .code[readonly] {
    color: var(--muted);
  }
  .code {
    font-family: var(--mono);
    font-size: calc(11px * var(--font-scale, 1));
  }
</style>
