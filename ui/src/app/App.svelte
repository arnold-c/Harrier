<script lang="ts">
  // The shell: tabs, the app-wide actions (from key bindings and the menu),
  // drag-and-drop import, the Settings dialog, and the full-screen import
  // review and merge views, which replace the tabs while open.
  import { onMount } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { api, errorMessage, inTauri, onMenu, servedByServer } from "../api/client";
  import { onFileDrop } from "../api/files";
  import { exportLibraryDialog } from "./library";
  import { importDropped, importFilesDialog, importFolderDialog, importGcAthleteDialog, importPaths, scanDuplicatesDialog } from "./import";
  import type { SegmentInfo } from "../api/client";
  import { bindings, handleKey, loadBindings, onActions, runAction, shortcutHint } from "./actions";
  import type { ActionId } from "./actions";
  import {
    dataVersion,
    defaultOverviewRange,
    hasUserPickedRange,
    parseDefaultOverviewRange,
    resolveDefaultOverviewRange,
    restoreCustomRanges,
    seasonsReversed,
    selectedActivity,
    tab,
    units,
  } from "../state/context";
  import {
    activeOverlay,
    backLabel,
    canGoBack,
    canGoForward,
    closeOverlay,
    forwardLabel,
    goBack,
    goForward,
    initNavigationHistory,
    openOverlay,
    replaceOverlay,
    replaceRangeChoice,
  } from "../state/history";
  import { metricInfos } from "../lib/metrics";
  import { notify } from "../lib/ask";
  import { loadPlugins } from "../plugins/host";
  import { loadChartScripts, watchChartScripts } from "../scripts/host";
  import { loadTileDefaults } from "../layout/tile-defaults";
  import { restoreAppearance } from "../lib/appearance";
  import { restoreSports } from "../lib/sports.svelte";
  import { restoreEquipment } from "../lib/equipment.svelte";
  import { FONT_STEPS, fontScale, restoreDisplay, restoreUnits, setFontScale, setUnits, setZoom, stepFrom, zoom } from "../lib/display";
  import { get } from "svelte/store";
  import type { Tab } from "../state/context";
  import { loadPlannerPrefs } from "../state/planner";
  import Dialogs from "./Dialogs.svelte";
  import Jobs from "./Jobs.svelte";
  import ReviewDialog from "./ReviewDialog.svelte";
  import ReviewView from "./ReviewView.svelte";
  import BikeReviewView from "./BikeReviewView.svelte";
  import ScanDialog from "./ScanDialog.svelte";
  import SegmentReviewDialog from "./SegmentReviewDialog.svelte";
  import { fullScreen, openReview, scanOpen, showFullScreen, staged } from "./review";
  import { closeSettings, openSettings, settingsTab, settingsToReopen } from "./settings";
  import { athleteSettingsOpen, bodyImportOpen, showOnAthleteTab, thresholdProposal } from "./athlete";
  import { athleteOfMenuItem, newAthleteDialog, recomputeEveryAthlete, switchAthlete } from "../state/athletes";
  import MergeScreen from "../views/merge/MergeScreen.svelte";
  import SearchPalette from "./SearchPalette.svelte";
  import ActivitiesView from "../views/activities/ActivitiesView.svelte";
  import OverviewView from "../views/overview/OverviewView.svelte";
  import CalendarView from "../views/calendar/CalendarView.svelte";
  import PlanView from "../views/plan/PlanView.svelte";
  import TodayPanel from "../views/plan/TodayPanel.svelte";
  import SegmentsView from "../views/segments/SegmentsView.svelte";
  import AthleteView from "../views/athlete/AthleteView.svelte";
  import AthleteSettingsDialog from "../views/athlete/AthleteSettingsDialog.svelte";
  import BodyCsvImport from "../views/athlete/BodyCsvImport.svelte";
  import SaveThresholdsDialog from "../views/athlete/SaveThresholdsDialog.svelte";
  import CpFitDialog from "../views/overview/CpFitDialog.svelte";
  import CpTimelineGanttModal from "../views/overview/CpTimelineGanttModal.svelte";
  import SettingsDialog from "../views/settings/SettingsDialog.svelte";

  const TABS: { id: Tab; label: string; action: ActionId }[] = [
    { id: "activities", label: "Activities", action: "tab-activities" },
    { id: "overview", label: "Overview", action: "tab-overview" },
    { id: "calendar", label: "Calendar", action: "tab-calendar" },
    { id: "plan", label: "Plan", action: "tab-plan" },
    { id: "segments", label: "Segments", action: "tab-segments" },
    { id: "athlete", label: "Athlete", action: "tab-athlete" },
  ];

  let searching = $state(false);
  let dropping = $state(false);
  let calendarDate = $state<string | null>(null);
  let allSegments = $state<SegmentInfo[]>([]);
  let segmentReviewOpen = $state(false);
  const unconfirmedSegments = $derived(allSegments.filter((s) => s.confirmed === false));
  /** Activities whose bike differs from bike maintenance's. */
  let bikeConflicts = $state(0);

  function openActivity(id: number) {
    selectedActivity.set(id);
    tab.set("activities");
  }

  /** The tab `by` places along, wrapping around. */
  function stepTab(by: number) {
    const i = TABS.findIndex((t) => t.id === get(tab));
    tab.set(TABS[(i + by + TABS.length) % TABS.length].id);
  }

  onMount(() => {
    const offHistory = initNavigationHistory();
    const offActions = onActions({
      ...Object.fromEntries(TABS.map((t) => [t.action, () => tab.set(t.id)])),
      "tab-next": () => stepTab(1),
      "tab-previous": () => stepTab(-1),
      "nav-back": () => {
        if (get(settingsTab) === null) goBack();
      },
      "nav-forward": () => {
        if (get(settingsTab) === null) goForward();
      },
      settings: () => openSettings(),
      search: () => (searching = true),
      "import-files": importFilesDialog,
      "import-folder": importFolderDialog,
      "import-gc-athlete": importGcAthleteDialog,
      "import-review": openReview,
      "import-scan": () => scanOpen.set(true),
      "garmin-sync": () => api.garminSync(null).catch((e) => notify(errorMessage(e))),
      "duplicates-scan": scanDuplicatesDialog,
      "segments-review": () => (segmentReviewOpen = true),
      "export-library": exportLibraryDialog,
      "recompute-metrics": () =>
        api
          .recomputeMetrics("out_of_date")
          .then(() => notify("Recomputing out-of-date metrics in the background."))
          .catch((e) => notify(errorMessage(e))),
      "zoom-in": () => setZoom(stepFrom(get(zoom), 1)),
      "zoom-out": () => setZoom(stepFrom(get(zoom), -1)),
      "zoom-reset": () => setZoom(1),
      "text-larger": () => setFontScale(stepFrom(get(fontScale), 1, FONT_STEPS)),
      "text-smaller": () => setFontScale(stepFrom(get(fontScale), -1, FONT_STEPS)),
      "text-reset": () => setFontScale(1),
      "units-toggle": () => setUnits(get(units) === "metric" ? "imperial" : "metric"),
      "recompute-every-athlete": recomputeEveryAthlete,
      "athlete-new": () => newAthleteDialog(),
      "athlete-settings": () => athleteSettingsOpen.set(true),
      "body-import": () => bodyImportOpen.set(true),
      "thresholds-edit": () => showOnAthleteTab({ section: "thresholds" }),
      "zones-bike-power": () => showOnAthleteTab({ section: "zones", sport: "bike", kind: "power" }),
      "zones-run-power": () => showOnAthleteTab({ section: "zones", sport: "run", kind: "power" }),
      "zones-run-pace": () => showOnAthleteTab({ section: "zones", sport: "run", kind: "pace" }),
      "zones-hr": () => showOnAthleteTab({ section: "zones", sport: null, kind: "hr" }),
    });
    return () => {
      offActions();
      offHistory();
    };
  });

  $effect(() => {
    void $dataVersion;
    if (inTauri()) {
      api.metricInfos().then((m) => metricInfos.set(m));
      api.segmentsList().then((s) => (allSegments = s)).catch(() => {});
      api.bikeLinkStatus().then((s) => (bikeConflicts = s.counts.conflicts + s.counts.proposals)).catch(() => {});
      restoreEquipment().catch(() => {});
    }
  });

  // The bike maintenance link syncs in the background: pick up what it
  // brought every minute.
  onMount(() => {
    if (!inTauri()) return;
    const timer = setInterval(() => {
      api
        .bikeLinkStatus()
        .then((s) => {
          const waiting = s.counts.conflicts + s.counts.proposals;
          if (waiting !== bikeConflicts) bikeConflicts = waiting;
        })
        .catch(() => {});
    }, 60_000);
    return () => clearInterval(timer);
  });

  onMount(() => {
    if (!inTauri()) return;
    restoreUnits().catch(() => {});
    api
      .settingsGet("overview_seasons_reversed")
      .then((v) => typeof v === "boolean" && seasonsReversed.set(v))
      .catch(() => {});
    // The default may be a custom range, so both load before it resolves.
    Promise.all([api.settingsGet("overview_default_range"), restoreCustomRanges().catch(() => {})])
      .then(async ([raw]) => {
        if (raw !== null && raw !== undefined) {
          defaultOverviewRange.set(parseDefaultOverviewRange(raw));
        }
        const def = get(defaultOverviewRange);
        if (hasUserPickedRange()) return;
        const seasons = def.type === "season" ? await api.seasonsList().catch(() => []) : [];
        if (hasUserPickedRange()) return;
        replaceRangeChoice(resolveDefaultOverviewRange(def, seasons));
      })
      .catch(() => {});
    loadPlugins().catch(() => {});
    loadChartScripts().catch(() => {});
    const unScripts = watchChartScripts();
    restoreDisplay().catch(() => {});
    restoreAppearance().catch(() => {});
    restoreSports().catch(() => {});
    restoreEquipment().catch(() => {});
    loadTileDefaults().catch(() => {});
    // `?activity=<id>` (as bike maintenance links to an activity) opens it.
    const linked = Number(new URLSearchParams(location.search).get("activity"));
    if (Number.isInteger(linked) && linked > 0) openActivity(linked);
    loadBindings().catch(() => {});
    loadPlannerPrefs().catch(() => {});
    // Activities left waiting for review by an earlier session.
    openReview().catch(() => {});
    // Settings, as they were before choosing another athlete there.
    const reopen = settingsToReopen();
    if (reopen) openSettings(reopen);
    // The Athlete menu's Switch Athlete items carry the athlete's id.
    const unMenu = onMenu((action) => {
      const athlete = athleteOfMenuItem(action);
      if (athlete === null) runAction(action);
      else switchAthlete(athlete);
    });
    const unDrop = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "enter" || e.payload.type === "over") dropping = true;
      else if (e.payload.type === "leave") dropping = false;
      else if (e.payload.type === "drop") {
        dropping = false;
        importPaths(e.payload.paths);
      }
    });
    // A page served by harrier-server gets the browser's drops: files
    // are uploaded, then imported.
    const unBrowserDrop = servedByServer() ? onFileDrop(window, (on) => (dropping = on), importDropped) : () => {};
    return () => {
      unMenu.then((f) => f());
      unDrop.then((f) => f());
      unScripts.then((f) => f());
      unBrowserDrop();
    };
  });
</script>

<svelte:window onkeydown={handleKey} />

{#if $fullScreen?.kind === "review"}
  <ReviewView ids={$fullScreen.ids} />
{:else if $fullScreen?.kind === "bikes"}
  <BikeReviewView />
{:else if $fullScreen?.kind === "merge"}
  <MergeScreen queue={$fullScreen.queue} />
{:else}
  <div class="shell" class:dropping inert={$settingsTab !== null}>
    <nav>
      <div class="nav-history">
        <button
          class="icon"
          onclick={goBack}
          disabled={!$canGoBack}
          title={$backLabel ? `Back to ${$backLabel}${shortcutHint($bindings, "nav-back")}` : `Back${shortcutHint($bindings, "nav-back")}`}
          aria-label="Back"
        >‹</button>
        <button
          class="icon"
          onclick={goForward}
          disabled={!$canGoForward}
          title={$forwardLabel ? `Forward to ${$forwardLabel}${shortcutHint($bindings, "nav-forward")}` : `Forward${shortcutHint($bindings, "nav-forward")}`}
          aria-label="Forward"
        >›</button>
      </div>
      {#each TABS as t (t.id)}
        <button class:active={$tab === t.id} onclick={() => tab.set(t.id)} title={shortcutHint($bindings, t.action).trim()}>{t.label}</button>
      {/each}
      <span class="grow"></span>
      {#if $staged.length > 0}
        <button onclick={openReview} title="New activities from the watched folders wait for review">Review ({$staged.length})</button>
      {/if}
      {#if bikeConflicts > 0}
        <button onclick={() => showFullScreen({ kind: "bikes" })} title="Activities given different bikes here and in bike maintenance">
          Bike review ({bikeConflicts})
        </button>
      {/if}
      {#if unconfirmedSegments.length > 0}
        <button
          class="seg-review-btn"
          onclick={() => (segmentReviewOpen = true)}
          title="Imported segments with suggested sports waiting for confirmation"
        >
          Review segments ({unconfirmedSegments.length})
        </button>
      {/if}
      <button onclick={() => (searching = true)} title={shortcutHint($bindings, "search").trim()}>Search</button>
      <button class="primary" onclick={importFilesDialog}>Import…</button>
      <button class="icon" onclick={() => openSettings()} title={`Settings${shortcutHint($bindings, "settings")}`} aria-label="Settings">⚙</button>
    </nav>
    <TodayPanel />
    <main>
      {#if $tab === "activities"}
        <ActivitiesView />
      {:else if $tab === "overview"}
        <OverviewView />
      {:else if $tab === "calendar"}
        <CalendarView focus={calendarDate} />
      {:else if $tab === "plan"}
        <PlanView />
      {:else if $tab === "segments"}
        <SegmentsView />
      {:else}
        <AthleteView />
      {/if}
    </main>
  </div>
{/if}

{#if $activeOverlay?.kind === "cp-fit"}
  {#key $activeOverlay.fit?.id ?? "new"}
    <CpFitDialog
      initialFit={$activeOverlay.fit}
      onclose={closeOverlay}
      onopentimeline={(sport) => openOverlay({ kind: "cp-timeline", sport })}
      onselectfit={(f) => openOverlay({ kind: "cp-fit", fit: f })}
    />
  {/key}
{:else if $activeOverlay?.kind === "cp-timeline"}
  {#key $activeOverlay.sport ?? "bike"}
    <CpTimelineGanttModal
      initialSport={$activeOverlay.sport ?? "bike"}
      onclose={closeOverlay}
      onopenfit={(f) => openOverlay({ kind: "cp-fit", fit: f })}
      onsportchange={(sport) => replaceOverlay({ kind: "cp-timeline", sport })}
    />
  {/key}
{/if}

{#if $settingsTab}
  <SettingsDialog tab={$settingsTab} onclose={closeSettings} />
{/if}

{#if $athleteSettingsOpen}
  <AthleteSettingsDialog onclose={() => athleteSettingsOpen.set(false)} />
{/if}

{#if $thresholdProposal}
  {#key $thresholdProposal}
    <SaveThresholdsDialog proposal={$thresholdProposal} onclose={() => thresholdProposal.set(null)} />
  {/key}
{/if}

{#if $bodyImportOpen}
  <BodyCsvImport onclose={() => bodyImportOpen.set(false)} />
{/if}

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

{#if segmentReviewOpen}
  <SegmentReviewDialog segments={allSegments} onclose={() => (segmentReviewOpen = false)} />
{/if}

<ReviewDialog />
<ScanDialog />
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
  .nav-history {
    display: flex;
    gap: 2px;
    padding-right: 4px;
    margin-right: 2px;
    border-right: 1px solid var(--border);
  }
  .nav-history button {
    padding: 0 7px;
    font-size: calc(16px * var(--font-scale, 1));
    line-height: 1;
  }
  .nav-history button:disabled {
    opacity: 0.35;
    cursor: default;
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
  nav button.seg-review-btn {
    border-color: #d97706;
    background: rgba(245, 158, 11, 0.16);
    color: #b45309;
    font-weight: 600;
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
