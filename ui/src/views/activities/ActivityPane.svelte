<script lang="ts">
  // One activity's header and pages (Summary, Plots, Laps, Sets, Map, plus
  // user pages). The Activities tab shows the selected activity in it; the
  // import review and merge views show staged and previewed activities.
  // Only one pane is mounted at a time: it drives the shared activity stores.
  import { onMount } from "svelte";
  import type { Snippet } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { Sport } from "../../api/client";
  import { onActions } from "../../app/actions";
  import { MERGE_CTA_LABEL, mergeFieldHighlights, openDuplicateMerge, pendingMergesByActivity } from "../../app/review";
  import { SPORT_LABELS, activityDate, activityTime, placesSummary, subSportKey, subSportLabel } from "../../lib/format";
  import { sportPatch } from "../../lib/sports";
  import { activitySportColour, activitySportKey, pickableSports, sports, subSportsOf } from "../../lib/sports.svelte";
  import { categoryLabel, slotsFor } from "../../lib/equipment";
  import { equipment } from "../../lib/equipment.svelte";
  import { makeContext } from "../../layout/context";
  import { askConfirm, askText, notify } from "../../lib/ask";
  import { candidateFor, dropCandidate, routeCandidates, sessionSkippedRouteActivities, skipRouteForNow } from "../../lib/segments";
  import PageView from "../../layout/PageView.svelte";
  import { activityDetail, bumpData, clearActivitySelection, dataVersion, draftVersion, selectedSegment, tab, unitPrefs, xAxis } from "../../state/context";
  import DataEditor from "../edit/DataEditor.svelte";
  import { speedOverrides } from "../../lib/pace";
  import { kindTitle } from "../../lib/groups";
  import { groups } from "../../state/groups";
  import SelectionStrip from "./SelectionStrip.svelte";

  let {
    id,
    deletable = true,
    onremoved,
    actions,
  }: {
    id: number;
    /** Offer Delete in the header. */
    deletable?: boolean;
    /** Called after the activity is deleted. */
    onremoved?: () => void;
    /** Extra header buttons, before Delete. */
    actions?: Snippet;
  } = $props();

  let error = $state<string | null>(null);

  $effect(() => {
    const shown = id;
    void $dataVersion;
    clearActivitySelection();
    api
      .getActivity(shown)
      .then((d) => {
        activityDetail.set(d);
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });
  onMount(() => () => activityDetail.set(null));

  const activity = $derived($activityDetail?.activity ?? null);
  /** The group this is the combined activity of: its name and kind are the group's. */
  const groupView = $derived(activity ? ($groups.byCombined.get(activity.id) ?? null) : null);
  const pendingMerge = $derived(activity && deletable ? ($pendingMergesByActivity.get(activity.id) ?? null) : null);
  const showRouteProposal = $derived.by(() => {
    const d = $activityDetail;
    if (!deletable || !d) return false;
    if (d.has_route_segment || d.route_proposal_skipped) return false;
    if ($sessionSkippedRouteActivities.has(d.activity.id)) return false;
    return d.channels.includes("lat") && d.channels.includes("lon") && (d.activity.distance_m ?? 0) >= 200;
  });
  /** The discovered route candidate this activity follows, when route discovery found one. */
  const candidate = $derived(activity ? candidateFor($routeCandidates, activity.id) : null);
  /** Activities the proposal speaks for: the candidate's group, else this one. */
  const proposalIds = $derived(candidate?.matched_activity_ids ?? (activity ? [activity.id] : []));
  let routeName = $state("");
  let routeSubSport = $state("");
  let routeBusy = $state(false);
  let routeForActivityId = $state<number | null>(null);

  $effect(() => {
    const a = activity;
    if (!a || routeForActivityId === a.id) return;
    routeForActivityId = a.id;
    routeName = a.name;
    routeSubSport = a.sub_sport ?? candidate?.common_sub_sport ?? "";
  });

  async function acceptRouteProposal() {
    if (!activity) return;
    routeBusy = true;
    try {
      const created = await api.segmentsCreateRoute(
        activity.id,
        routeName.trim() || activity.name,
        routeSubSport.trim() || null,
      );
      dropCandidate(activity.id);
      notify(`Route “${created.segment.name}” created; matching against your history…`);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      routeBusy = false;
    }
  }

  async function skipRoutePermanently() {
    if (!activity) return;
    routeBusy = true;
    try {
      for (const aid of proposalIds) await api.segmentsSkipRouteProposal(aid, true);
      dropCandidate(activity.id);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      routeBusy = false;
    }
  }
  const activeHighlights = $derived(
    activity && $mergeFieldHighlights?.previewId === activity.id ? $mergeFieldHighlights.fields : null,
  );
  const sportDiff = $derived(activeHighlights?.sport && activeHighlights.sport.diff !== "agree" ? activeHighlights.sport : null);
  const nameDiff = $derived(activeHighlights?.name && activeHighlights.name.diff !== "agree" ? activeHighlights.name : null);
  // Deduplicated unconfirmed segments matched on this activity.
  const unconfirmedEfforts = $derived.by(() => {
    const efforts = $activityDetail?.efforts ?? [];
    const seen = new Set<number>();
    const out: typeof efforts = [];
    for (const e of efforts) {
      if (e.segment_confirmed === false && !seen.has(e.segment_id)) {
        seen.add(e.segment_id);
        out.push(e);
      }
    }
    return out;
  });
  let segmentSports = $state<Record<number, Sport>>({});
  let confirmingSegmentId = $state<number | null>(null);

  async function confirmSegmentOnActivity(segmentId: number, fallbackSport: Sport) {
    confirmingSegmentId = segmentId;
    try {
      await api.segmentsConfirm(segmentId, segmentSports[segmentId] ?? fallbackSport);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      confirmingSegmentId = null;
    }
  }

  async function deleteSegmentOnActivity(segmentId: number, name: string) {
    if (!(await askConfirm(`Delete the suggested segment “${name}” and its efforts?`, { action: "Delete", danger: true }))) return;
    confirmingSegmentId = segmentId;
    try {
      await api.segmentsDelete(segmentId);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      confirmingSegmentId = null;
    }
  }
  // Rebuild the chart context only when what charts see changes, not on
  // every reload of the activity (editing notes would remount the tiles).
  const info = $derived(
    activity
      ? JSON.stringify([activity.id, activity.sport, activityDate(activity.start_utc, activity.tz_offset_s), activity.sub_sport, activity.custom_sport])
      : "",
  );
  const ctx = $derived.by(() => {
    void $xAxis;
    void $unitPrefs;
    void $speedOverrides;
    if (!info) return null;
    const [id, sport, date, sub_sport, custom_sport] = JSON.parse(info) as [number, Sport, string, string | null, string | null];
    return makeContext({ activity: { id, sport, date, sub_sport, custom_sport }, range: null, season: null });
  });
  // The draft's changes reload the charts too, while editing data.
  const version = $derived($dataVersion + $draftVersion);

  /** The data editor is open below the pages, for the activity shown. */
  let editingData = $state<number | null>(null);
  const editorOpen = $derived(activity !== null && editingData === activity.id);

  async function rename() {
    if (!activity) return;
    const name = await askText(groupView ? "Group name" : "Activity name", activity.name);
    if (!name || name === activity.name) return;
    if (groupView) await api.groupsUpdate({ ...groupView.group, name });
    else await api.updateActivity(activity.id, { name });
    bumpData();
  }

  /** The activity's sport among the user's sports: its own one, else the built-in one. */
  const sportKey = $derived(activity ? activitySportKey(activity) : "");

  // The sport's common sub-sports, plus the activity's own if it is another.
  const subSports = $derived.by(() => {
    if (!activity) return [];
    const common = subSportsOf(sportKey);
    const own = activity.sub_sport;
    return own && !common.includes(own) ? [...common, own] : common;
  });

  async function changeSport(key: string) {
    if (!activity) return;
    // A sub-sport only carries over when the new sport has it too.
    const patch = sportPatch(key, sports.all, activity.sub_sport);
    if (!patch) return;
    await api.updateActivity(activity.id, patch);
    bumpData();
  }

  // Option value that asks for a sub-sport name; not a valid FIT name.
  const OTHER_SUB_SPORT = "*other";

  async function changeSubSport(select: HTMLSelectElement) {
    if (!activity) return;
    const current = activity.sub_sport;
    let sub: string | null = select.value || null;
    if (sub === OTHER_SUB_SPORT) {
      const typed = (await askText("Sub-sport, e.g. commuting"))?.trim();
      sub = typed ? subSportKey(typed) : current;
    }
    if (sub === current) {
      select.value = current ?? "";
      return;
    }
    await api.updateActivity(activity.id, { sub_sport: sub });
    bumpData();
  }

  /** The activity's equipment slots, one per category for its sport. */
  const slots = $derived(activity ? slotsFor(equipment.all, activity) : []);

  /** Puts an item in one of the activity's slots (clears it for ""). */
  async function changeEquipment(category: string, select: HTMLSelectElement, current: number | undefined) {
    if (!activity) return;
    try {
      await api.setActivityEquipment([activity.id], category, select.value ? Number(select.value) : null);
      bumpData();
    } catch (e) {
      select.value = String(current ?? "");
      notify(errorMessage(e));
    }
  }

  async function remove() {
    if (!deletable || !activity) return;
    const parts = $activityDetail?.merged_from?.length ?? 0;
    const merged = parts
      ? ` It was merged from ${parts} activities kept hidden: deleting it deletes them too, or puts them back if set so in Settings → Data handling → Merging. Use Merged from… → Undo merge to get them back instead.`
      : " Its original file is kept, so it can be imported again.";
    if (!(await askConfirm(`Delete “${activity.name}”?${merged}`, { action: "Delete", danger: true }))) return;
    await api.deleteActivity(activity.id);
    onremoved?.();
    bumpData();
  }

  onMount(() =>
    onActions({
      "activity-rename": rename,
      "activity-delete": remove,
      "x-axis-toggle": () => xAxis.update((x) => (x === "time" ? "distance" : "time")),
    }),
  );
</script>

<section class="main">
  {#if error}<p class="error">{error}</p>{/if}
  {#if activity && ctx}
    <header class="row">
      {#if groupView}
        <span class="chip group-kind" title="A session done in parts; each part has its own page">{kindTitle(groupView.group.kind)}</span>
      {:else}
      <span
        class="merge-wrap"
        class:merge-existing={sportDiff?.diff === "existing_only"}
        class:merge-incoming={sportDiff?.diff === "incoming_only"}
        class:merge-conflict={sportDiff?.diff === "conflict"}
        title={sportDiff?.tooltip}
      >
        <select
          class="sport"
          style:background={activitySportColour(activity)}
          value={sportKey}
          onchange={(e) => changeSport((e.target as HTMLSelectElement).value)}
        >
          {#each pickableSports(sportKey) as d (d.key)}
            <option value={d.key}>{d.label}</option>
          {/each}
        </select>
        {#if sportDiff}
          <button
            type="button"
            class="merge-pill"
            class:pill-orange={sportDiff.diff === "existing_only"}
            class:pill-blue={sportDiff.diff === "incoming_only"}
            class:pill-red={sportDiff.diff === "conflict"}
            onclick={sportDiff.onCycle}
            title={sportDiff.tooltip}
          >{sportDiff.selectedLabel}{sportDiff.diff === "conflict" ? " ⇄" : ""}</button>
        {/if}
      </span>
      <select title="Sub-sport" value={activity.sub_sport ?? ""} onchange={(e) => changeSubSport(e.target as HTMLSelectElement)}>
        <option value="">No sub-sport</option>
        {#each subSports as sub (sub)}
          <option value={sub}>{subSportLabel(sub)}</option>
        {/each}
        <option value={OTHER_SUB_SPORT}>Other…</option>
      </select>
      {#each slots as slot (slot.category)}
        <select
          title={categoryLabel(slot.category)}
          value={String(slot.current?.id ?? "")}
          onchange={(e) => changeEquipment(slot.category, e.target as HTMLSelectElement, slot.current?.id)}
        >
          <option value="">No {slot.category}</option>
          {#each slot.options as item (item.id)}
            <option value={String(item.id)}>{item.name}</option>
          {/each}
        </select>
      {/each}
      {/if}
      <div
        class="title-wrap grow"
        class:merge-existing={nameDiff?.diff === "existing_only"}
        class:merge-incoming={nameDiff?.diff === "incoming_only"}
        class:merge-conflict={nameDiff?.diff === "conflict"}
        title={nameDiff?.tooltip}
      >
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <h2 class="grow" title="Click to rename" onclick={rename}>{activity.name}</h2>
        {#if nameDiff}
          <button
            type="button"
            class="merge-pill"
            class:pill-orange={nameDiff.diff === "existing_only"}
            class:pill-blue={nameDiff.diff === "incoming_only"}
            class:pill-red={nameDiff.diff === "conflict"}
            onclick={nameDiff.onCycle}
            title={nameDiff.tooltip}
          >{nameDiff.selectedLabel}{nameDiff.diff === "conflict" ? " ⇄" : ""}</button>
        {/if}
      </div>
      <span class="muted">{activityTime(activity.start_utc, activity.tz_offset_s)}</span>
      <label class="muted">
        x
        <select bind:value={$xAxis}>
          <option value="time">time</option>
          <option value="distance">distance</option>
        </select>
      </label>
      {@render actions?.()}
      {#if deletable && !groupView && ($activityDetail?.channels.length ?? 0) > 0}
        <button
          type="button"
          class:active={editorOpen}
          title="Edit the activity's samples in a grid, with the charts following"
          onclick={() => (editingData = editorOpen ? null : activity.id)}
        >Edit data</button>
      {/if}
      {#if pendingMerge}
        <button
          type="button"
          class="pending-merge-cta"
          onclick={() => openDuplicateMerge(pendingMerge, "library")}
          title={`Pending import waiting for review (“${pendingMerge.activity.name}”) — open side-by-side merge comparison`}
        >{MERGE_CTA_LABEL}</button>
      {/if}
      {#if deletable}<button class="danger" onclick={remove}>Delete</button>{/if}
    </header>
    <SelectionStrip />
    {#if unconfirmedEfforts.length > 0}
      <div class="unconfirmed-box" role="region" aria-label="Unconfirmed segments">
        <div class="unconfirmed-head">
          <strong>Suggested segments needing confirmation</strong>
          <span class="muted">Verify the inferred sport or remove the suggestion.</span>
        </div>
        <div class="unconfirmed-list">
          {#each unconfirmedEfforts as e (e.segment_id)}
            {@const fallback = e.segment_sport ?? activity.sport}
            {@const name = e.segment_name ?? `Segment ${e.segment_id}`}
            <div class="unconfirmed-item">
              <a
                href="#top"
                class="seg-name"
                onclick={(ev) => {
                  ev.preventDefault();
                  selectedSegment.set(e.segment_id);
                  tab.set("segments");
                }}
              >{name}</a>
              <select
                aria-label={`Sport for ${name}`}
                value={segmentSports[e.segment_id] ?? fallback}
                disabled={confirmingSegmentId === e.segment_id}
                onchange={(ev) => (segmentSports = { ...segmentSports, [e.segment_id]: (ev.target as HTMLSelectElement).value as Sport })}
              >
                {#each Object.entries(SPORT_LABELS) as [key, label] (key)}
                  <option value={key}>{label}</option>
                {/each}
              </select>
              <button
                class="primary"
                disabled={confirmingSegmentId === e.segment_id}
                onclick={() => confirmSegmentOnActivity(e.segment_id, fallback)}
              >Confirm</button>
              <button
                class="danger"
                disabled={confirmingSegmentId === e.segment_id}
                onclick={() => deleteSegmentOnActivity(e.segment_id, name)}
              >Delete</button>
            </div>
          {/each}
        </div>
      </div>
    {/if}
    <PageView tab="activities" {ctx} {version} banner={routeProposal} />
    {#if editorOpen && $activityDetail}
      <div class="editor-dock">
        {#key activity.id}
          <DataEditor {activity} channels={$activityDetail.channels} onclose={() => (editingData = null)} />
        {/key}
      </div>
    {/if}
  {/if}
</section>

<!-- Under the page tabs (Summary, Plots, Laps, ...), above the tiles. -->
{#snippet routeProposal()}
  {#if showRouteProposal && activity}
    <div class="route-proposal-box row" role="region" aria-label="Create full-route segment">
      <strong>Track this GPS route?</strong>
      {#if candidate}
        <span class="muted route-context" title={candidate.places.join(" → ")}>
          {candidate.match_count > 1 ? `Followed by ${candidate.match_count} activities` : "Not repeated yet"}{#if candidate.places.length} · {placesSummary(candidate.places)}{/if}
        </span>
      {/if}
      <input
        class="route-name-input"
        type="text"
        bind:value={routeName}
        placeholder={activity.name}
        disabled={routeBusy}
        aria-label="Proposed route name"
      />
      <select
        aria-label="Proposed route sub-sport"
        bind:value={routeSubSport}
        disabled={routeBusy}
      >
        <option value="">No sub-sport</option>
        {#each subSports as sub (sub)}
          <option value={sub}>{subSportLabel(sub)}</option>
        {/each}
        {#if routeSubSport && !subSports.includes(routeSubSport)}
          <option value={routeSubSport}>{subSportLabel(routeSubSport)}</option>
        {/if}
      </select>
      <button type="button" class="primary" disabled={routeBusy} onclick={acceptRouteProposal}>Create route</button>
      <button
        type="button"
        disabled={routeBusy}
        onclick={() => skipRouteForNow(proposalIds)}
        title="Hide for this session; offered again later"
      >Skip for now</button>
      <button
        type="button"
        disabled={routeBusy}
        onclick={skipRoutePermanently}
        title={proposalIds.length > 1
          ? `Never suggest this route for its ${proposalIds.length} activities again`
          : "Never suggest a route for this activity again"}
      >Skip permanently</button>
    </div>
  {/if}
{/snippet}

<style>
  .main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    /* The page view fills what is left and fits its tiles to it. */
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  h2 {
    margin: 0;
    font-size: calc(17px * var(--font-scale, 1));
    cursor: text;
  }
  .editor-dock {
    flex: 0 0 40%;
    min-height: 160px;
    display: flex;
    flex-direction: column;
  }
  header {
    padding: 4px 4px 0;
  }
  .group-kind {
    background: var(--accent);
  }
  .sport {
    color: #fff;
    border: none;
  }
  .unconfirmed-box {
    margin: 0 4px;
    padding: 8px 10px;
    border: 1.5px solid #d97706;
    border-radius: 6px;
    background: rgba(245, 158, 11, 0.12);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .unconfirmed-head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 8px;
  }
  .unconfirmed-head strong {
    color: #b45309;
  }
  .unconfirmed-list {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .unconfirmed-item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px;
    border: 1px solid rgba(217, 119, 6, 0.45);
    border-radius: 5px;
    background: var(--panel);
  }
  .seg-name {
    font-weight: 600;
  }
  .merge-wrap,
  .title-wrap {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    border-radius: 5px;
  }
  .title-wrap {
    min-width: 0;
  }
  .title-wrap h2 {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .merge-existing {
    border: 1.5px solid #ea580c;
    background: rgba(234, 88, 12, 0.12);
    padding: 2px 5px;
  }
  .merge-incoming {
    border: 1.5px solid #2563eb;
    background: rgba(37, 99, 235, 0.12);
    padding: 2px 5px;
  }
  .merge-conflict {
    border: 1.5px solid #dc2626;
    background: rgba(220, 38, 38, 0.12);
    padding: 2px 5px;
  }
  .merge-pill {
    font-size: calc(10px * var(--font-scale, 1));
    font-weight: 600;
    padding: 1px 5px;
    border-radius: 4px;
    white-space: nowrap;
    cursor: pointer;
    flex-shrink: 0;
  }
  .pill-orange {
    border: 1px solid #ea580c;
    background: rgba(234, 88, 12, 0.18);
    color: #c2410c;
  }
  .pill-blue {
    border: 1px solid #2563eb;
    background: rgba(37, 99, 235, 0.18);
    color: #1d4ed8;
  }
  .pill-red {
    border: 1px solid #dc2626;
    background: rgba(220, 38, 38, 0.18);
    color: #b91c1c;
  }
  .pending-merge-cta {
    background: #ea580c;
    border-color: #c2410c;
    color: #fff;
    font-weight: 600;
    padding: 4px 12px;
    line-height: 1.25;
    white-space: nowrap;
  }
  .pending-merge-cta:hover {
    background: #c2410c;
    border-color: #9a3412;
    color: #fff;
  }
  .route-proposal-box {
    margin: 0 4px;
    padding: 6px 10px;
    border: 1.5px solid #2563eb;
    border-radius: 6px;
    background: rgba(37, 99, 235, 0.09);
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .route-proposal-box strong {
    color: #1d4ed8;
  }
  .route-name-input {
    min-width: 160px;
    flex: 1 1 180px;
  }
  .route-context {
    flex: 1 1 100%;
    order: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: calc(11.5px * var(--font-scale, 1));
  }
</style>
