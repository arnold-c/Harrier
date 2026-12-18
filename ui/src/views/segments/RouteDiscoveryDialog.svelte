<script lang="ts">
  // Bulk route discovery dialog: scans GPS activities not yet covered by a
  // route segment, clusters repeated routes, and lets the user create each
  // route or skip it for now / permanently. Each candidate shows a sketch of
  // its track, the places it passes and its sub-sport, and can be opened in
  // the Activities tab to see the whole activity before deciding.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { RouteCandidate } from "../../api/client";
  import { notify } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, SUB_SPORTS, distance, elevation, placeRegion, placesSummary, subSportLabel } from "../../lib/format";
  import {
    discoverRoutes,
    dropCandidate,
    ensureRouteCandidates,
    routeCandidates,
    routeCandidatesOnly,
    sessionSkippedRouteActivities,
    skipRouteForNow,
    visibleCandidates,
  } from "../../lib/segments";
  import { bumpData, selectedActivity, sportUnits, tab } from "../../state/context";
  import TrackPreview from "./TrackPreview.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let loading = $state(false);
  let names = $state<Record<number, string>>({});
  let subSports = $state<Record<number, string>>({});
  let busyId = $state<number | null>(null);
  let error = $state<string | null>(null);

  const visible = $derived(visibleCandidates($routeCandidates ?? [], $sessionSkippedRouteActivities));

  async function load(rescan: boolean) {
    loading = true;
    error = null;
    try {
      const scan = api.segmentsDiscoverRoutes;
      const list = rescan ? await discoverRoutes(scan) : await ensureRouteCandidates(scan);
      names = Object.fromEntries(list.map((c) => [c.activity_id, c.name]));
      subSports = Object.fromEntries(list.map((c) => [c.activity_id, c.sub_sport ?? c.common_sub_sport ?? ""]));
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void load(false);
  });

  async function acceptCandidate(c: RouteCandidate) {
    busyId = c.activity_id;
    error = null;
    try {
      const routeName = (names[c.activity_id] ?? c.name).trim() || c.name;
      const sub = subSports[c.activity_id]?.trim() || null;
      const created = await api.segmentsCreateRoute(c.activity_id, routeName, sub);
      dropCandidate(c.activity_id);
      notify(`Route “${created.segment.name}” created; matching against history…`);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyId = null;
    }
  }

  async function skipPermanentlyCandidate(c: RouteCandidate) {
    busyId = c.activity_id;
    error = null;
    try {
      for (const aid of c.matched_activity_ids) {
        await api.segmentsSkipRouteProposal(aid, true);
      }
      dropCandidate(c.activity_id);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyId = null;
    }
  }

  /** Lists the candidates' activities in the Activities tab, showing `activity` when given. */
  function reviewInActivities(activity?: number) {
    routeCandidatesOnly.set(true);
    if (activity !== undefined) selectedActivity.set(activity);
    tab.set("activities");
    onclose();
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal discover-modal" role="dialog" aria-modal="true" aria-label="Discover GPS routes">
    <div class="modal-header">
      <div class="row">
        <h3 class="grow">Discover GPS routes</h3>
        <button
          type="button"
          onclick={() => reviewInActivities()}
          disabled={loading || visible.length === 0}
          title="Filter the Activities tab to activities that follow a potential route"
        >Review in activities</button>
        <button type="button" onclick={() => load(true)} disabled={loading}>Rescan</button>
        <button type="button" onclick={onclose}>Close</button>
      </div>
      <p class="muted intro">
        GPS activities not yet linked to a full-route segment are grouped below (repeated routes first). Accept a route to compare every activity that follows it, open it in Activities to see the whole activity first, or skip it for now or permanently.
      </p>
      {#if error}<p class="error">{error}</p>{/if}
    </div>

    <div class="modal-body">
      {#if loading}
        <p class="muted status">Scanning GPS tracks for matching routes…</p>
      {:else if visible.length === 0}
        <p class="muted status">No unrouted GPS routes to propose.</p>
      {:else}
        <ul class="cand-list">
          {#each visible as c (c.activity_id)}
            {@const busy = busyId === c.activity_id}
            {@const commonSubs = SUB_SPORTS[c.sport]}
            {@const curSub = subSports[c.activity_id] ?? ""}
            {@const shownSub = c.sub_sport ?? c.common_sub_sport}
            <li class="cand-row">
              <TrackPreview points={c.polyline} />
              <div class="cand-main">
                <div class="row cand-inputs">
                  <input
                    class="grow route-name"
                    type="text"
                    value={names[c.activity_id] ?? c.name}
                    oninput={(e) => (names = { ...names, [c.activity_id]: (e.target as HTMLInputElement).value })}
                    aria-label="Route name"
                    disabled={busy}
                  />
                  <select
                    aria-label="Route sub-sport"
                    value={curSub}
                    disabled={busy}
                    onchange={(e) => (subSports = { ...subSports, [c.activity_id]: (e.target as HTMLSelectElement).value })}
                  >
                    <option value="">No sub-sport</option>
                    {#each commonSubs as sub (sub)}
                      <option value={sub}>{subSportLabel(sub)}</option>
                    {/each}
                    {#if curSub && !commonSubs.includes(curSub)}
                      <option value={curSub}>{subSportLabel(curSub)}</option>
                    {/if}
                  </select>
                </div>
                <div class="muted meta">
                  <span>{SPORT_LABELS[c.sport]}{#if shownSub} · {subSportLabel(shownSub)}{/if}</span>
                  <span>· {distance(c.length_m, $sportUnits(c.sport, shownSub), 2)}</span>
                  <span>· ↑ {elevation(c.gain_m, $sportUnits(c.sport, shownSub))}</span>
                  <span>· {c.date}</span>
                  {#if c.match_count > 1}
                    <span class="match-pill">{c.match_count} matching activities</span>
                  {/if}
                </div>
                {#if c.places.length}
                  <div class="muted meta places" title={c.places.join(" → ")}>
                    {placesSummary(c.places)}
                    {#if placeRegion(c.places[0])}<span class="region">({placeRegion(c.places[0])})</span>{/if}
                  </div>
                {/if}
              </div>
              <div class="row cand-actions">
                <button type="button" class="primary" disabled={busy} onclick={() => acceptCandidate(c)}>Create route</button>
                <button
                  type="button"
                  disabled={busy}
                  onclick={() => reviewInActivities(c.activity_id)}
                  title="Open this activity in the Activities tab, listing only activities with a potential route"
                >Show activity</button>
                <button type="button" disabled={busy} onclick={() => skipRouteForNow(c.matched_activity_ids)} title="Hide for this session">Skip for now</button>
                <button type="button" class="danger" disabled={busy} onclick={() => skipPermanentlyCandidate(c)} title="Never propose this route for these activities again">Skip permanently</button>
              </div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </div>
</div>

<style>
  .discover-modal {
    width: min(960px, 94vw);
    max-width: 94vw;
    max-height: 82vh;
    padding: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .modal-header {
    flex: none;
    padding: 14px 16px 10px;
    border-bottom: 1px solid var(--border);
  }
  .modal-header h3 {
    margin: 0;
  }
  .modal-header .row {
    gap: 6px;
  }
  .intro {
    margin: 6px 0 0;
  }
  .modal-body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 8px 16px 14px;
  }
  .status {
    margin: 12px 0;
  }
  .cand-list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 8px;
  }
  .cand-row {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 10px;
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    justify-content: space-between;
  }
  .cand-main {
    flex: 1 1 360px;
    min-width: 0;
    display: grid;
    gap: 4px;
  }
  .cand-inputs {
    gap: 6px;
  }
  .route-name {
    min-width: 160px;
  }
  .meta {
    font-size: calc(11.5px * var(--font-scale, 1));
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .places {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .region {
    opacity: 0.8;
  }
  .match-pill {
    font-size: calc(10.5px * var(--font-scale, 1));
    font-weight: 600;
    padding: 1px 6px;
    border-radius: 4px;
    background: rgba(37, 99, 235, 0.14);
    border: 1px solid #2563eb;
    color: #1d4ed8;
  }
  .cand-actions {
    gap: 6px;
    flex-wrap: wrap;
  }
</style>
