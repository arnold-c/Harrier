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
  import { SPORT_COLOURS, SPORT_LABELS, SUB_SPORTS, activityDate, activityTime, subSportKey, subSportLabel } from "../../lib/format";
  import { makeContext } from "../../layout/context";
  import { askConfirm, askText } from "../../lib/ask";
  import PageView from "../../layout/PageView.svelte";
  import { activityDetail, bumpData, clearActivitySelection, dataVersion, units, xAxis } from "../../state/context";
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
  // Rebuild the chart context only when what charts see changes, not on
  // every reload of the activity (editing notes would remount the tiles).
  const info = $derived(
    activity ? `${activity.id}|${activity.sport}|${activityDate(activity.start_utc, activity.tz_offset_s)}|${activity.sub_sport ?? ""}` : "",
  );
  const ctx = $derived.by(() => {
    void $xAxis;
    void $units;
    if (!info) return null;
    const [aid, sport, date, sub] = info.split("|");
    return makeContext({ activity: { id: Number(aid), sport: sport as Sport, date, sub_sport: sub || null }, range: null, season: null });
  });
  const version = $derived($dataVersion);

  async function rename() {
    if (!activity) return;
    const name = await askText("Activity name", activity.name);
    if (name && name !== activity.name) {
      await api.updateActivity(activity.id, { name });
      bumpData();
    }
  }

  // The sport's common sub-sports, plus the activity's own if it is another.
  const subSports = $derived.by(() => {
    if (!activity) return [];
    const common = SUB_SPORTS[activity.sport];
    const own = activity.sub_sport;
    return own && !common.includes(own) ? [...common, own] : common;
  });

  async function changeSport(sport: Sport) {
    if (!activity) return;
    // A sub-sport only carries over when the new sport has it too.
    const sub = activity.sub_sport;
    const keep = sub !== null && SUB_SPORTS[sport].includes(sub);
    await api.updateActivity(activity.id, { sport, sub_sport: keep ? sub : null });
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

  async function remove() {
    if (!deletable || !activity) return;
    if (!(await askConfirm(`Delete “${activity.name}”? Its original file is kept, so it can be imported again.`, { action: "Delete", danger: true }))) return;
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
      <select
        class="sport"
        style:background={SPORT_COLOURS[activity.sport]}
        value={activity.sport}
        onchange={(e) => changeSport((e.target as HTMLSelectElement).value as Sport)}
      >
        {#each Object.entries(SPORT_LABELS) as [key, label] (key)}
          <option value={key}>{label}</option>
        {/each}
      </select>
      <select title="Sub-sport" value={activity.sub_sport ?? ""} onchange={(e) => changeSubSport(e.target as HTMLSelectElement)}>
        <option value="">No sub-sport</option>
        {#each subSports as sub (sub)}
          <option value={sub}>{subSportLabel(sub)}</option>
        {/each}
        <option value={OTHER_SUB_SPORT}>Other…</option>
      </select>
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <h2 class="grow" title="Click to rename" onclick={rename}>{activity.name}</h2>
      <span class="muted">{activityTime(activity.start_utc, activity.tz_offset_s)}</span>
      <label class="muted">
        x
        <select bind:value={$xAxis}>
          <option value="time">time</option>
          <option value="distance">distance</option>
        </select>
      </label>
      {@render actions?.()}
      {#if deletable}<button class="danger" onclick={remove}>Delete</button>{/if}
    </header>
    <SelectionStrip />
    <PageView tab="activities" {ctx} {version} />
  {/if}
</section>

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
  header {
    padding: 4px 4px 0;
  }
  .sport {
    color: #fff;
    border: none;
  }
</style>
