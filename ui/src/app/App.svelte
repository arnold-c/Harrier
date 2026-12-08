<script lang="ts">
  // The shell: tabs, keyboard shortcuts, menu actions, drag-and-drop import.
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { api, inTauri, onMenu } from "../api/client";
  import { exportLibraryDialog } from "./library";
  import { importFilesDialog, importFolderDialog, importPaths } from "./import";
  import { dataVersion, selectedActivity, tab, units } from "../state/context";
  import { metricInfos } from "../lib/metrics";
  import { loadPlugins } from "../plugins/host";
  import { loadChartScripts, watchChartScripts } from "../scripts/host";
  import { loadTileDefaults } from "../layout/tile-defaults";
  import { FONT_STEPS, fontScale, restoreDisplay, setFontScale, setZoom, stepFrom, zoom } from "../lib/display";
  import { get } from "svelte/store";
  import type { Tab } from "../state/context";
  import Dialogs from "./Dialogs.svelte";
  import Jobs from "./Jobs.svelte";
  import SearchPalette from "./SearchPalette.svelte";
  import ActivitiesView from "../views/activities/ActivitiesView.svelte";
  import OverviewView from "../views/overview/OverviewView.svelte";
  import CalendarView from "../views/calendar/CalendarView.svelte";
  import SegmentsView from "../views/segments/SegmentsView.svelte";
  import AthleteView from "../views/athlete/AthleteView.svelte";
  import SettingsView from "../views/settings/SettingsView.svelte";

  const TABS: { id: Tab; label: string; key: string }[] = [
    { id: "activities", label: "Activities", key: "1" },
    { id: "overview", label: "Overview", key: "2" },
    { id: "calendar", label: "Calendar", key: "3" },
    { id: "segments", label: "Segments", key: "4" },
    { id: "athlete", label: "Athlete", key: "5" },
    { id: "settings", label: "Settings", key: "6" },
  ];

  let searching = $state(false);
  let dropping = $state(false);
  let calendarDate = $state<string | null>(null);

  function openActivity(id: number) {
    selectedActivity.set(id);
    tab.set("activities");
  }

  function menu(action: string) {
    if (action === "import-files") importFilesDialog();
    else if (action === "import-folder") importFolderDialog();
    else if (action === "search") searching = true;
    else if (action === "export-library") exportLibraryDialog();
  }

  function keydown(e: KeyboardEvent) {
    if (!(e.metaKey || e.ctrlKey)) return;
    if (e.key === "k") {
      searching = true;
      e.preventDefault();
    } else if (["=", "+", "-", "0", "≠", "–", "º"].includes(e.key) || ["Equal", "Minus", "Digit0"].includes(e.code)) {
      // ⌘+ / ⌘- / ⌘0: zoom. With ⌥ (which changes e.key on macOS, so
      // match e.code too): text size only.
      const by = e.code === "Digit0" ? 0 : e.code === "Minus" ? -1 : 1;
      if (e.altKey) setFontScale(by === 0 ? 1 : stepFrom(get(fontScale), by, FONT_STEPS));
      else setZoom(by === 0 ? 1 : stepFrom(get(zoom), by));
      e.preventDefault();
    } else {
      const t = TABS.find((t) => t.key === e.key);
      if (t) {
        tab.set(t.id);
        e.preventDefault();
      }
    }
  }

  $effect(() => {
    void $dataVersion;
    if (inTauri()) api.metricInfos().then((m) => metricInfos.set(m));
  });

  onMount(() => {
    if (!inTauri()) return;
    api.settingsGet("units").then((u) => (u === "imperial" || u === "metric") && units.set(u));
    loadPlugins().catch(() => {});
    loadChartScripts().catch(() => {});
    const unScripts = watchChartScripts();
    restoreDisplay().catch(() => {});
    loadTileDefaults().catch(() => {});
    const unMenu = onMenu(menu);
    const unDrop = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "enter" || e.payload.type === "over") dropping = true;
      else if (e.payload.type === "leave") dropping = false;
      else if (e.payload.type === "drop") {
        dropping = false;
        importPaths(e.payload.paths);
      }
    });
    return () => {
      unMenu.then((f) => f());
      unDrop.then((f) => f());
      unScripts.then((f) => f());
    };
  });
</script>

<svelte:window onkeydown={keydown} />

<div class="shell" class:dropping>
  <nav>
    {#each TABS as t (t.id)}
      <button class:active={$tab === t.id} onclick={() => tab.set(t.id)} title={`⌘${t.key}`}>{t.label}</button>
    {/each}
    <span class="grow"></span>
    <button onclick={() => (searching = true)} title="⌘K">Search</button>
    <button class="primary" onclick={importFilesDialog}>Import…</button>
  </nav>
  <main>
    {#if $tab === "activities"}
      <ActivitiesView />
    {:else if $tab === "overview"}
      <OverviewView />
    {:else if $tab === "calendar"}
      <CalendarView focus={calendarDate} />
    {:else if $tab === "segments"}
      <SegmentsView />
    {:else if $tab === "athlete"}
      <AthleteView />
    {:else}
      <SettingsView />
    {/if}
  </main>
</div>

{#if dropping}
  <div class="drop">Drop to import</div>
{/if}

{#if searching}
  <SearchPalette
    onclose={() => (searching = false)}
    onactivity={openActivity}
    onday={(d) => {
      calendarDate = d;
      tab.set("calendar");
    }}
  />
{/if}

<Jobs />
<Dialogs />

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  nav {
    display: flex;
    gap: 4px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }
  nav button {
    border-color: transparent;
    background: transparent;
  }
  nav button.active {
    background: var(--panel-2);
    border-color: var(--border);
    font-weight: 600;
  }
  nav button.primary {
    background: var(--accent);
    color: var(--accent-fg);
  }
  main {
    flex: 1;
    min-height: 0;
  }
  .drop {
    position: fixed;
    inset: 12px;
    border: 3px dashed var(--accent);
    border-radius: 16px;
    background: var(--selection);
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: calc(22px * var(--font-scale, 1));
    pointer-events: none;
  }
</style>
