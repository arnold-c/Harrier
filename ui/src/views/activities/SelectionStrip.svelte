<script lang="ts">
  // Numbers for the brushed range, with its HR drift, and actions on it:
  // add as a test interval, create a segment, save the aerobic threshold
  // (drift test) or the anaerobic threshold (Uphill Athlete's all-out test:
  // the range's mean HR, power and grade-adjusted pace).
  import { onMount } from "svelte";
  import { api, errorMessage, getStreams } from "../../api/client";
  import { onActions } from "../../app/actions";
  import type { RangeStats } from "../../api/client";
  import { nearestIndex } from "../../charts/util";
  import { escapeClose } from "../../lib/escape";
  import { SUB_SPORTS, activityDate, distance, duration, elevation, speed, subSportKey, subSportLabel } from "../../lib/format";
  import { activityDetail, bumpData, selection, sportUnits, xAxis } from "../../state/context";
  import { activityActions } from "../../layout/context";
  import { notify } from "../../lib/ask";
  import { thresholdProposal } from "../../app/athlete";
  import { aetVerdict } from "../../charts/activity-summary";
  import type { ThresholdKind } from "../../api/client";

  let stats = $state<RangeStats | null>(null);
  let seconds = $state<[number, number] | null>(null);
  let error = $state<string | null>(null);
  let info = $state<string | null>(null);
  let creatingSeg = $state<{ id: number; range: [number, number]; name: string; subSport: string; customSub: string } | null>(null);

  /** The selection in seconds; distance selections are mapped through the distance stream. */
  async function toSeconds(sel: [number, number], id: number): Promise<[number, number]> {
    if ($xAxis === "time") return sel;
    const s = await getStreams(id, ["distance"]);
    const d = s.channels.distance;
    if (!d) return sel;
    return [nearestIndex(d, sel[0]), nearestIndex(d, sel[1])];
  }

  $effect(() => {
    const sel = $selection;
    const detail = $activityDetail;
    stats = null;
    seconds = null;
    info = null;
    if (!sel || !detail) return;
    const id = detail.activity.id;
    toSeconds(sel, id)
      .then(async (secs) => {
        seconds = secs;
        stats = await api.rangeStats(id, secs[0], secs[1]);
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  const ch = (c: string) => stats?.channels.find((x) => x.channel === c);

  async function addTest() {
    if (!seconds || !$activityDetail) return;
    try {
      await activityActions($activityDetail.activity.id).addTestIntervalRange(seconds[0], seconds[1]);
      info = "Added as a test interval.";
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function createSegment() {
    if (!seconds || !$activityDetail) return;
    const a = $activityDetail.activity;
    creatingSeg = {
      id: a.id,
      range: [seconds[0], seconds[1]],
      name: "",
      subSport: a.sub_sport ?? "",
      customSub: "",
    };
  }

  async function submitSegment() {
    if (!creatingSeg) return;
    const { id, range, name, subSport, customSub } = creatingSeg;
    const resolvedSub =
      subSport === "*other"
        ? customSub.trim()
          ? subSportKey(customSub.trim())
          : null
        : subSport || null;
    try {
      const created = await api.segmentsCreate(id, range[0], range[1], name, resolvedSub);
      creatingSeg = null;
      // A toast, since reloading the activity clears the selection and this strip.
      notify(`Segment “${created.segment.name}” created; matching it against your history…`);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const kept = (values: { kind: ThresholdKind; value: number | null | undefined }[]) =>
    values.filter((v): v is { kind: ThresholdKind; value: number } => v.value != null && v.value > 0);

  function saveAet() {
    const d = stats?.drift;
    const a = $activityDetail?.activity;
    if (!d || !a || !seconds) return;
    thresholdProposal.set({
      title: "Save the aerobic threshold",
      detail: `From the selection's ${d.percent.toFixed(1)} % HR drift. ${aetVerdict(d.percent).text} The power and pace are the first half's, at that heart rate.`,
      values: kept([
        { kind: "aet_hr", value: Math.round(d.hr) },
        { kind: "aet_power", value: d.power && Math.round(d.power) },
        { kind: "aet_pace", value: d.speed },
      ]),
      sport: a.sport,
      sub_sport: a.sub_sport,
      date: activityDate(a.start_utc, a.tz_offset_s),
      source: `aet_test:${a.id}`,
    });
  }

  function saveAnt() {
    const a = $activityDetail?.activity;
    const hr = ch("hr")?.avg;
    if (!stats || !a || !hr) return;
    const power = ch("power")?.avg;
    thresholdProposal.set({
      title: "Save the anaerobic threshold",
      detail: `Uphill Athlete's test: the mean over ${duration(stats.duration_s)} at the hardest pace you can hold (30–60 minutes). AnT power is saved as FTP.`,
      values: kept([
        { kind: "lthr", value: Math.round(hr) },
        { kind: "ftp", value: power && Math.round(power) },
        { kind: "threshold_pace", value: a.sport === "bike" ? null : stats.avg_gap_speed },
      ]),
      sport: a.sport,
      sub_sport: a.sub_sport,
      date: activityDate(a.start_utc, a.tz_offset_s),
      source: `ant_test:${a.id}`,
    });
  }

  onMount(() =>
    onActions({
      // Nothing selected leaves Escape to anything else that uses it.
      "selection-clear": () => {
        if ($selection === null) return false;
        selection.set(null);
      },
      "selection-segment": () => $activityDetail?.channels.includes("lat") && createSegment(),
      "selection-test": () => $activityDetail?.activity.is_test && addTest(),
    }),
  );
</script>

{#if stats && $activityDetail}
  {@const a = $activityDetail.activity}
  {@const u = $sportUnits(a.sport, a.sub_sport)}
  <div class="strip panel row">
    <b>Selection</b>
    <span>{duration(stats.duration_s)}</span>
    {#if stats.distance_m !== null}<span>{distance(stats.distance_m, u, 2)}</span>{/if}
    {#if stats.distance_m}<span>{speed(stats.distance_m / stats.duration_s, u, a.sport)}</span>{/if}
    {#if ch("hr")?.avg}<span>HR {Math.round(ch("hr")!.avg!)} / {Math.round(ch("hr")!.max!)}</span>{/if}
    {#if ch("power")?.avg}<span>{Math.round(ch("power")!.avg!)} W</span>{/if}
    {#if stats.np}<span>NP {Math.round(stats.np)} W</span>{/if}
    {#if stats.np_wkg}<span>{stats.np_wkg.toFixed(2)} W/kg</span>{/if}
    {#if stats.ascent_m}<span>↑ {elevation(stats.ascent_m, u)}</span>{/if}
    {#if stats.vam && stats.ascent_m && stats.ascent_m > 20}<span>VAM {Math.round(stats.vam)} m/h</span>{/if}
    {#if stats.drift}
      <span title={`HR drift between the selection's halves, on ${stats.drift.basis === "power" ? "power" : "grade-adjusted pace"}. 3.5–5 % marks the aerobic threshold.`}>
        Drift {stats.drift.percent.toFixed(1)} %
      </span>
    {/if}
    <span class="grow"></span>
    {#if info}<span class="muted">{info}</span>{/if}
    {#if stats.drift}
      <button class:primary={aetVerdict(stats.drift.percent).found} onclick={saveAet} title="Save the HR this selection started at as your aerobic threshold">Save as AeT…</button>
    {/if}
    {#if ch("hr")?.avg && stats.duration_s >= 1200}
      <button onclick={saveAnt} title="Save this all-out effort's mean HR, power and pace as your anaerobic threshold">Save as AnT…</button>
    {/if}
    {#if a.is_test}<button onclick={addTest}>Add as test interval</button>{/if}
    {#if $activityDetail.channels.includes("lat")}<button onclick={createSegment}>Create segment</button>{/if}
    <button onclick={() => selection.set(null)}>Clear</button>
  </div>
{/if}
{#if error}<p class="error">{error}</p>{/if}

{#if creatingSeg && $activityDetail}
  {@const a = $activityDetail.activity}
  {@const subs = SUB_SPORTS[a.sport]}
  <div class="modal-backdrop" use:escapeClose={() => (creatingSeg = null)}>
    <div class="modal seg-form" role="dialog" aria-modal="true" aria-label="Create segment">
      <h3>Create segment</h3>
      <label>
        Name
        <input
          type="text"
          bind:value={creatingSeg.name}
          placeholder={`Segment from ${a.name}`}
          onkeydown={(e) => e.key === "Enter" && void submitSegment()}
        />
      </label>
      <label>
        Sub-sport
        <select bind:value={creatingSeg.subSport}>
          <option value="">None (use efforts)</option>
          {#each subs as sub (sub)}
            <option value={sub}>{subSportLabel(sub)}</option>
          {/each}
          {#if a.sub_sport && !subs.includes(a.sub_sport)}
            <option value={a.sub_sport}>{subSportLabel(a.sub_sport)}</option>
          {/if}
          <option value="*other">Other…</option>
        </select>
      </label>
      {#if creatingSeg.subSport === "*other"}
        <label>
          Custom sub-sport
          <input type="text" bind:value={creatingSeg.customSub} placeholder="e.g. commuting" />
        </label>
      {/if}
      <div class="row">
        <span class="grow"></span>
        <button type="button" onclick={() => (creatingSeg = null)}>Cancel</button>
        <button type="button" class="primary" onclick={submitSegment}>Create</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .strip {
    padding: 4px 8px;
    flex-wrap: wrap;
    font-variant-numeric: tabular-nums;
  }
  .seg-form {
    display: grid;
    gap: 8px;
  }
  .seg-form h3 {
    margin: 0;
  }
  .seg-form label {
    display: grid;
    grid-template-columns: 110px 1fr;
    gap: 8px;
    align-items: center;
  }
</style>
