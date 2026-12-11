<script lang="ts">
  // Bulk route discovery dialog: scans GPS activities not yet covered by a
  // route segment, clusters repeated routes, and lets the user create each
  // route or skip it for now / permanently.
  import { onMount } from "svelte";
  import { api, errorMessage } from "../../api/client";
  import type { RouteCandidate } from "../../api/client";
  import { notify } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { SPORT_LABELS, SUB_SPORTS, distance, elevation, subSportLabel } from "../../lib/format";
  import { sessionSkippedRouteActivities, skipRouteForNow } from "../../lib/segments";
  import { bumpData, units } from "../../state/context";

  let { onclose }: { onclose: () => void } = $props();

  let loading = $state(true);
  let candidates = $state<RouteCandidate[]>([]);
  let names = $state<Record<number, string>>({});
  let subSports = $state<Record<number, string>>({});
  let busyId = $state<number | null>(null);
  let error = $state<string | null>(null);

  const visible = $derived(
    candidates.filter((c) => !$sessionSkippedRouteActivities.has(c.activity_id)),
  );

  async function scan() {
    loading = true;
    error = null;
    try {
      const list = await api.segmentsDiscoverRoutes(60);
      candidates = list;
      names = Object.fromEntries(list.map((c) => [c.activity_id, c.name]));
      subSports = Object.fromEntries(list.map((c) => [c.activity_id, c.sub_sport ?? ""]));
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    void scan();
  });

  async function acceptCandidate(c: RouteCandidate) {
    busyId = c.activity_id;
    error = null;
    try {
      const routeName = (names[c.activity_id] ?? c.name).trim() || c.name;
      const sub = subSports[c.activity_id]?.trim() || null;
      const created = await api.segmentsCreateRoute(c.activity_id, routeName, sub);
      candidates = candidates.filter((x) => x.activity_id !== c.activity_id);
      notify(`Route “${created.segment.name}” created; matching against history…`);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyId = null;
    }
  }

  function skipForNowCandidate(c: RouteCandidate) {
    skipRouteForNow(c.matched_activity_ids);
  }

  async function skipPermanentlyCandidate(c: RouteCandidate) {
    busyId = c.activity_id;
    error = null;
    try {
      for (const aid of c.matched_activity_ids) {
        await api.segmentsSkipRouteProposal(aid, true);
      }
      candidates = candidates.filter((x) => x.activity_id !== c.activity_id);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busyId = null;
    }
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal discover-modal" role="dialog" aria-modal="true" aria-label="Discover GPS routes">
    <div class="modal-header">
      <div class="row">
        <h3 class="grow">Discover GPS routes</h3>
        <button type="button" onclick={scan} disabled={loading}>Rescan</button>
        <button type="button" onclick={onclose}>Close</button>
      </div>
      <p class="muted intro">
        GPS activities not yet linked to a full-route segment are grouped below (repeated routes first). Accept a route to compare every activity that follows it, or skip it for now or permanently.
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
            <li class="cand-row">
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
                  <span>{SPORT_LABELS[c.sport]}</span>
                  <span>· {distance(c.length_m, $units, 2)}</span>
                  <span>· ↑ {elevation(c.gain_m, $units)}</span>
                  <span>· {c.date}</span>
                  {#if c.match_count > 1}
                    <span class="match-pill">{c.match_count} matching activities</span>
                  {/if}
                </div>
              </div>
              <div class="row cand-actions">
                <button type="button" class="primary" disabled={busy} onclick={() => acceptCandidate(c)}>Create route</button>
                <button type="button" disabled={busy} onclick={() => skipForNowCandidate(c)} title="Hide for this session">Skip for now</button>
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
    width: min(860px, 92vw);
    max-width: 92vw;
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
    gap: 8px;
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
