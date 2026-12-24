<script lang="ts">
  // Chart scripts: where the files live, which editor opens them, and
  // whether a new script opens in it or Harrier only says where it is.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import { chooseLocation } from "../../lib/dialog";
  import { loadChartScripts } from "../../scripts/host";

  let folder = $state("");
  let custom = $state(false);
  let editor = $state("");
  let openOnCreate = $state(true);
  let renameMode = $state<"copy" | "move">("copy");
  let error = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    folder = await api.chartsFolder();
    custom = typeof (await api.settingsGet("charts_folder")) === "string";
    editor = ((await api.settingsGet("chart_editor_command")) as string | null) ?? "";
    openOnCreate = (await api.settingsGet("chart_open_on_create")) !== false;
    renameMode = (await api.settingsGet("chart_rename")) === "move" ? "move" : "copy";
  });

  async function run(f: () => Promise<unknown>) {
    try {
      await f();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Moves to another folder (or back to the library's) and loads its scripts. */
  async function setFolder(next: string | null) {
    await run(async () => {
      folder = await api.setChartsFolder(next);
      custom = next !== null;
      await loadChartScripts();
    });
  }

  async function chooseFolder() {
    const f = await chooseLocation("folder", "Folder for chart scripts", { current: folder || null });
    if (f) await setFolder(f);
  }
</script>

<h3>Chart scripts</h3>
<p class="muted">
  A chart script is a JavaScript file drawing with d3, edited in your own editor. Charts are the <code>.js</code>
  files at the top of the folder; put code they share in subfolders (<code>import {"{"} pace {"}"} from "./lib/pace.js"</code>),
  and packages you add, such as Arquero, in <code>imports.json</code> (see <code>harrier.d.ts</code>). Harrier watches the folder and redraws a
  chart each time its file is saved, so an editor that saves as you type shows changes live (in Neovim:
  <code>autocmd TextChanged,TextChangedI */charts/*.js silent! write</code>). Add one with “New chart script…” when
  adding a tile. The folder holds <code>harrier.d.ts</code> and a <code>jsconfig.json</code> so your editor's
  JavaScript language server can check scripts, and errors are listed in <code>.harrier-errors</code> for a quickfix
  list (<code>:cfile .harrier-errors</code>).
</p>
{#if error}<p class="error">{error}</p>{/if}
<div class="form">
  <label>Folder
    <span class="row">
      <code class="grow">{folder}</code>
      <button onclick={chooseFolder}>Choose…</button>
      {#if custom}<button onclick={() => setFolder(null)} title="The charts folder inside the library">Use default</button>{/if}
    </span>
  </label>
  <label>Editor command
    <input
      bind:value={editor}
      onchange={() => run(() => api.settingsSet("chart_editor_command", editor.trim()))}
      placeholder="Empty: $VISUAL or $EDITOR in a Terminal window"
      title={"Run by your login shell. {file} is the script and {line} the line to open at, for example: kitty nvim +{line} {file}, or code -g {file}:{line}"}
    />
  </label>
  <label>New scripts
    <span class="row">
      <input
        type="checkbox"
        bind:checked={openOnCreate}
        onchange={() => run(() => api.settingsSet("chart_open_on_create", openOnCreate))}
      />
      <span class="muted">{openOnCreate ? "Open in the editor" : "Only show a notification with the file's location"}</span>
    </span>
  </label>
  <label>Renaming a chart
    <select bind:value={renameMode} onchange={() => run(() => api.settingsSet("chart_rename", renameMode))}>
      <option value="copy">Copies its file; other tiles keep the original</option>
      <option value="move">Moves its file; every page uses the new name</option>
    </select>
  </label>
</div>

<style>
  h3 {
    margin: 4px 0 8px;
  }
  .form {
    display: grid;
    gap: 8px;
  }
  .form label {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 8px;
    align-items: center;
  }
</style>
