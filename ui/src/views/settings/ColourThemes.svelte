<script lang="ts">
  // Colour themes: the built-in ones and the user's. A user makes a theme by
  // duplicating one and changing its colours, which show as they change
  // while the theme is in use. Themes are shared as JSON.
  import { appearance, deleteTheme, previewTheme, saveTheme, setAppearance, userThemes } from "../../lib/appearance";
  import { askConfirm, askText } from "../../lib/ask";
  import { THEME_COLOURS, allThemes, copyTheme, isBuiltin, isColour, parseTheme, themeColours, toHex, withRgb } from "../../lib/themes";
  import type { ColourKey, ColourTheme } from "../../lib/themes";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  const themes = $derived(allThemes($userThemes));
  let editingId = $state<string | null>(null);
  const editing = $derived($userThemes.find((t) => t.id === editingId) ?? null);
  const SWATCHES: ColourKey[] = ["bg", "panel", "fg", "accent", "ctl", "atl", "tsb"];

  const newId = () => `theme-${crypto.randomUUID()}`;

  /** Adds `theme` and uses it for its scheme, so its changes show. */
  async function add(theme: ColourTheme) {
    await saveTheme(theme);
    await setAppearance({ ...$appearance, [theme.scheme]: theme.id });
    editingId = theme.id;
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
    if (editingId === theme.id) editingId = null;
    await feedback.run(() => deleteTheme(theme.id));
  }

  function rename(theme: ColourTheme, name: string) {
    if (name.trim()) feedback.run(() => saveTheme({ ...theme, name: name.trim() }));
  }

  const withColour = (theme: ColourTheme, key: ColourKey, value: string): ColourTheme => ({ ...theme, colours: { ...theme.colours, [key]: value } });

  function typed(theme: ColourTheme, key: ColourKey, value: string) {
    if (!isColour(value)) {
      feedback.error = `“${value}” is not a colour. Use a CSS colour such as #f4efe6 or rgba(0, 0, 0, 0.1).`;
      return;
    }
    feedback.run(() => saveTheme(withColour(theme, key, value.trim())));
  }

  const read = (e: Event) => (e.target as HTMLInputElement).value;
</script>

<div class="row"><h3 class="grow">Colour themes</h3><button onclick={importTheme} title="Add a theme from JSON someone shared">Import theme…</button></div>
<p class="muted">To make your own theme, duplicate one and change its colours. A theme in use shows its changes as you make them.</p>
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
            <button onclick={() => (editingId = editingId === t.id ? null : t.id)}>{editingId === t.id ? "Done" : "Edit"}</button>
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
    <label class="name">Name <input value={editing.name} onchange={(e) => rename(editing, read(e))} /></label>
    <div class="colours">
      {#each THEME_COLOURS as c (c.key)}
        <label>
          <span>{c.label}</span>
          <input
            type="color"
            aria-label={`${c.label} colour`}
            value={toHex(colours[c.key])}
            oninput={(e) => previewTheme(withColour(editing, c.key, withRgb(colours[c.key], read(e))))}
            onchange={(e) => feedback.run(() => saveTheme(withColour(editing, c.key, withRgb(colours[c.key], read(e)))))}
          />
          <input class="code" aria-label={`${c.label} CSS colour`} value={colours[c.key]} onchange={(e) => typed(editing, c.key, read(e))} />
        </label>
      {/each}
    </div>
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
    flex-direction: column;
    gap: 8px;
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
  .code {
    font-family: var(--mono);
    font-size: calc(11px * var(--font-scale, 1));
  }
</style>
