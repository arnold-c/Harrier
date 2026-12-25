<script lang="ts">
  // Settings, in a large dialog over the dimmed app: a tab per area, the
  // library's shared ones first, then the athlete's own under a choice of
  // athlete, and a search that filters every tab at once.
  import { onDestroy } from "svelte";
  import type { Component } from "svelte";
  import { SETTINGS_GROUPS, SETTINGS_TABS, reopenSettingsAfterReload } from "../../app/settings";
  import type { SettingsTab } from "../../app/settings";
  import { athletes, currentAthlete, newAthleteDialog, switchAthlete } from "../../state/athletes";
  import { escapeClose } from "../../lib/escape";
  import { clearHighlights, filterSections, highlightMatches, queryWords } from "../../lib/settings-search";
  import AppearanceSettings from "./AppearanceSettings.svelte";
  import AthleteInfo from "./AthleteInfo.svelte";
  import AthletesSettings from "./AthletesSettings.svelte";
  import ColourThemes from "./ColourThemes.svelte";
  import AutoImportSettings from "./AutoImportSettings.svelte";
  import ChartScripts from "./ChartScripts.svelte";
  import CustomMetrics from "./CustomMetrics.svelte";
  import EquipmentSettings from "./EquipmentSettings.svelte";
  import FoodTrackerSettings from "./FoodTrackerSettings.svelte";
  import GarminSettings from "./GarminSettings.svelte";
  import GeneralSettings from "./GeneralSettings.svelte";
  import Keybindings from "./Keybindings.svelte";
  import LibrarySettings from "./LibrarySettings.svelte";
  import MapSettings from "./MapSettings.svelte";
  import MatchSettings from "./MatchSettings.svelte";
  import MergeSettings from "./MergeSettings.svelte";
  import ProcessingSettings from "./ProcessingSettings.svelte";
  import ReadingSettings from "./ReadingSettings.svelte";
  import PageImport from "./PageImport.svelte";
  import PlannerSettings from "./PlannerSettings.svelte";
  import PlanTabSettings from "./PlanTabSettings.svelte";
  import SportSettings from "./SportSettings.svelte";
  import CalendarFeedSettings from "./CalendarFeedSettings.svelte";
  import Plugins from "./Plugins.svelte";
  import UnitSettings from "./UnitSettings.svelte";
  import ZonePriorities from "./ZonePriorities.svelte";

  let { tab, onclose }: { tab: SettingsTab; onclose: () => void } = $props();

  const SECTIONS: Record<SettingsTab, Component[]> = {
    general: [GeneralSettings, UnitSettings],
    appearance: [AppearanceSettings, ColourThemes],
    sports: [SportSettings],
    library: [LibrarySettings],
    matching: [MatchSettings],
    // How recordings become an activity's data, wherever they came from:
    // filling gaps, processing rules, and merging recordings of a session.
    data: [ReadingSettings, ProcessingSettings, MergeSettings],
    maps: [MapSettings],
    charts: [ChartScripts, Plugins],
    metrics: [CustomMetrics],
    "plan-tab": [PlanTabSettings],
    shortcuts: [Keybindings],
    profile: [AthletesSettings, AthleteInfo],
    zones: [ZonePriorities],
    import: [AutoImportSettings, GarminSettings, FoodTrackerSettings],
    // Bike maintenance's link sits under the bikes (EquipmentSettings).
    equipment: [EquipmentSettings],
    pages: [PageImport],
    planner: [PlannerSettings, CalendarFeedSettings],
  };

  /** Shows another athlete's settings: the window reloads on them, with Settings open on this tab. */
  function chooseAthlete(id: number) {
    if (id === $currentAthlete?.id) return;
    const shown = SETTINGS_TABS.find((t) => t.id === active);
    reopenSettingsAfterReload(shown?.group === "athlete" ? active : "profile");
    switchAthlete(id);
  }

  /** Adds an athlete; the window then shows them, with Settings open on their Profile. */
  function newAthlete() {
    newAthleteDialog(() => reopenSettingsAfterReload("profile"));
  }

  let active = $state<SettingsTab>("general");
  let query = $state("");
  /** Sections shown per tab by the search. */
  let counts = $state<Partial<Record<SettingsTab, number>>>({});
  let content = $state<HTMLElement>();
  let search = $state<HTMLInputElement>();
  const searching = $derived(queryWords(query).length > 0);
  const nothing = $derived(searching && Object.values(counts).every((n) => n === 0));

  $effect.pre(() => {
    active = tab;
  });

  function refilter() {
    if (!content) return;
    counts = Object.fromEntries(
      SETTINGS_TABS.map((t) => [t.id, filterSections(content!.querySelector<HTMLElement>(`[data-tab="${t.id}"]`)!, query)]),
    );
    highlightMatches(content, query);
  }

  $effect(() => {
    void query;
    refilter();
  });

  // Sections fill in as their settings load; filter what arrives too.
  $effect(() => {
    if (!content) return;
    const watch = new MutationObserver(refilter);
    watch.observe(content, { childList: true, subtree: true, characterData: true });
    return () => watch.disconnect();
  });

  onDestroy(clearHighlights);

  function choose(id: SettingsTab) {
    active = id;
    query = "";
  }

  function handleEscape() {
    if (query) query = "";
    else onclose();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "f" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      search?.focus();
    }
  }

  function focus(node: HTMLInputElement) {
    queueMicrotask(() => node.focus());
  }
</script>

<!-- A click outside the dialog closes it. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={(e) => e.target === e.currentTarget && onclose()}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="dialog modal-centred" role="dialog" aria-modal="true" aria-label="Settings" tabindex="-1" use:escapeClose={handleEscape} onkeydown={keydown}>
  <header>
    <h2>Settings</h2>
    <input bind:this={search} use:focus type="search" placeholder="Search settings" aria-label="Search settings" bind:value={query} />
    <span class="grow"></span>
    <button onclick={onclose} title="Close (Esc)">Done</button>
  </header>
  <nav aria-label="Settings tabs">
    {#each SETTINGS_GROUPS as g (g.id)}
      <div class="group" role="group" aria-labelledby={`settings-group-${g.id}`}>
        <h3 id={`settings-group-${g.id}`}>{g.label}</h3>
        <p class="muted note">{g.note}</p>
        {#if g.id === "athlete"}
          <div class="athlete">
            <select
              aria-label="The athlete whose settings these are"
              title="The athlete whose settings these are; choosing another shows theirs"
              value={$currentAthlete?.id}
              onchange={(e) => chooseAthlete(Number((e.target as HTMLSelectElement).value))}
            >
              {#each $athletes as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
            </select>
            <button type="button" class="add" onclick={newAthlete} title="Add an athlete and show their settings" aria-label="New athlete">+</button>
          </div>
        {/if}
        {#each SETTINGS_TABS.filter((t) => t.group === g.id) as t (t.id)}
          <button
            class:active={!searching && active === t.id}
            class:empty={searching && !counts[t.id]}
            onclick={() => choose(t.id)}
            aria-current={!searching && active === t.id ? "page" : undefined}
          >
            <span class="grow">{t.label}</span>
            {#if searching && counts[t.id]}<span class="count">{counts[t.id]}</span>{/if}
          </button>
        {/each}
      </div>
    {/each}
  </nav>
  <div class="content" class:searching bind:this={content}>
    {#each SETTINGS_TABS as t (t.id)}
      <div class="tab" data-tab={t.id} hidden={searching ? !counts[t.id] : active !== t.id}>
        <h2 class="tab-title">{SETTINGS_GROUPS.find((g) => g.id === t.group)?.label} · {t.label}</h2>
        {#each SECTIONS[t.id] as Section, i (i)}
          <section class="panel" data-section><Section /></section>
        {/each}
      </div>
    {/each}
  </div>
  {#if nothing}<p class="muted nothing">No settings match “{query.trim()}”.</p>{/if}
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 90;
    background: rgba(0, 0, 0, 0.5);
    backdrop-filter: grayscale(1) blur(2px);
    -webkit-backdrop-filter: grayscale(1) blur(2px);
  }
  /* Centred by `modal-centred` (styles.css). */
  .dialog {
    z-index: 91;
    width: min(1120px, 94vw);
    height: min(880px, calc(100vh - 2 * var(--modal-gap)));
    display: grid;
    grid-template: auto 1fr / 190px 1fr;
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 12px;
    box-shadow: 0 20px 70px rgba(0, 0, 0, 0.5);
    overflow: hidden;
    outline: none;
  }
  header {
    grid-column: 1 / -1;
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    background: var(--panel);
  }
  header h2 {
    margin: 0;
    font-size: calc(16px * var(--font-scale, 1));
  }
  header input {
    width: min(360px, 40vw);
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 8px;
    border-right: 1px solid var(--border);
    background: var(--panel);
    overflow: auto;
  }
  .group {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .group + .group {
    margin-top: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--border);
  }
  .group h3 {
    margin: 0 6px;
    font-size: calc(12px * var(--font-scale, 1));
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .group .note {
    margin: 0 6px 4px;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .athlete {
    display: flex;
    gap: 4px;
    margin: 0 4px 6px;
  }
  .athlete select {
    flex: 1;
    min-width: 0;
  }
  nav .athlete .add {
    justify-content: center;
    padding: 3px 8px;
    border-color: var(--border);
    background: var(--panel-2);
  }
  nav button {
    display: flex;
    align-items: center;
    text-align: left;
    border-color: transparent;
    background: transparent;
  }
  nav button.active {
    background: var(--selection);
    font-weight: 600;
  }
  nav button.empty {
    opacity: 0.45;
  }
  .count {
    min-width: 1.6em;
    padding: 0 5px;
    border-radius: 8px;
    background: var(--accent);
    color: var(--accent-fg);
    text-align: center;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .content {
    overflow: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .tab {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .tab-title {
    margin: 0;
    font-size: calc(14px * var(--font-scale, 1));
    color: var(--muted);
  }
  .content:not(.searching) .tab-title {
    display: none;
  }
  .nothing {
    position: absolute;
    left: 50%;
    top: 40%;
    margin: 0 0 0 95px;
    transform: translateX(-50%);
  }
  section {
    padding: 8px 12px;
  }
  /* The search hides rows; their own display styles must not show them. */
  .content :global([hidden]) {
    display: none !important;
  }
  .content :global(h3) {
    margin: 4px 0 8px;
  }
  .content :global(.fields) {
    display: grid;
    gap: 8px;
  }
  /* `.field`: a row like a label's, with nothing to edit. */
  .content :global(.fields > label),
  .content :global(.fields > .field) {
    display: grid;
    grid-template-columns: 160px 1fr;
    gap: 8px;
    align-items: center;
  }
</style>
