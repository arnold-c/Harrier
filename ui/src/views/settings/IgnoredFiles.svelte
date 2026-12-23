<script lang="ts">
  // The files the auto-import no longer offers, found by the date, sport
  // and sub-sport of the activity each holds, why it is there, or its name;
  // each can be put in the review list again or offered again.
  import { onMount } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { IgnoreReason, IgnoredFile, Sport } from "../../api/client";
  import { loadStaged } from "../../app/review";
  import { notify } from "../../lib/ask";
  import { SPORT_LABELS, duration, subSportLabel } from "../../lib/format";
  import { NO_IGNORED_FILTER, fileName, filterIgnored, ignoredDate, ignoredSports, ignoredSubSports } from "../../lib/ignored";
  import type { IgnoredFilter } from "../../lib/ignored";
  import { describeVerdict } from "../../lib/matching";

  const REASONS: Record<IgnoreReason, string> = {
    skipped: "skipped for good",
    merged: "merged into another activity",
    deleted: "deleted after import",
    unreadable: "nothing Harrier can read",
    matched: "stacked onto a library activity",
  };

  let ignored = $state<IgnoredFile[]>([]);
  let open = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let filter = $state<IgnoredFilter>({ ...NO_IGNORED_FILTER });

  const shown = $derived(filterIgnored(ignored, filter));
  const sports = $derived(ignoredSports(ignored));
  const subSports = $derived(ignoredSubSports(ignored, filter.sport));
  const narrowed = $derived(JSON.stringify(filter) !== JSON.stringify(NO_IGNORED_FILTER));

  async function load() {
    if (!inTauri()) return;
    loading = true;
    try {
      // The first time, files ignored before are read for what they hold.
      ignored = await api.ignoredFilesList();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      loading = false;
    }
  }

  onMount(load);

  function setSport(sport: Sport | "") {
    filter = { ...filter, sport, subSport: ignoredSubSports(ignored, sport).includes(filter.subSport) ? filter.subSport : "" };
  }

  async function allow(file: IgnoredFile) {
    try {
      await api.ignoredFilesAllow(file.file_hash);
      ignored = ignored.filter((f) => f !== file);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Puts the file in the review list now, without stacking it onto a match. */
  async function review(file: IgnoredFile) {
    try {
      await api.ignoredFilesReview(file.file_hash);
      ignored = ignored.filter((f) => f !== file);
      await loadStaged();
      notify(`${fileName(file.path) || "The file"} is waiting in the review list.`);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Puts every file shown in the review list. */
  async function reviewShown() {
    for (const f of shown.filter((f) => f.reason !== "unreadable")) await review(f);
  }

  const sportText = (f: IgnoredFile) =>
    f.activity ? `${SPORT_LABELS[f.activity.sport]}${f.activity.sub_sport ? ` · ${subSportLabel(f.activity.sub_sport)}` : ""}` : "";
</script>

<div>
  <button onclick={() => (open = !open)}>
    {open ? "Hide" : "Show"} files not offered again ({ignored.length})
  </button>
</div>
{#if open}
  {#if error}<p class="error">{error}</p>{/if}
  <div class="filters row">
    <input type="search" placeholder="Name" aria-label="Name contains" bind:value={filter.text} />
    <label>From <input type="date" bind:value={filter.from} /></label>
    <label>to <input type="date" bind:value={filter.to} /></label>
    <select aria-label="Sport" value={filter.sport} onchange={(e) => setSport((e.target as HTMLSelectElement).value as Sport | "")}>
      <option value="">Every sport</option>
      {#each sports as s (s)}<option value={s}>{SPORT_LABELS[s]}</option>{/each}
    </select>
    <select aria-label="Sub-sport" bind:value={filter.subSport} disabled={subSports.length === 0}>
      <option value="">Every sub-sport</option>
      {#each subSports as s (s)}<option value={s}>{subSportLabel(s)}</option>{/each}
    </select>
    <select aria-label="Why it is not offered" bind:value={filter.reason}>
      <option value="">Any reason</option>
      {#each Object.entries(REASONS) as [r, label] (r)}<option value={r}>{label}</option>{/each}
    </select>
    {#if narrowed}<button onclick={() => (filter = { ...NO_IGNORED_FILTER })}>Clear</button>{/if}
  </div>
  <div class="row summary">
    <span class="muted grow">{loading ? "Reading the files for what they hold…" : `${shown.length} of ${ignored.length} shown`}</span>
    {#if narrowed && shown.some((f) => f.reason !== "unreadable")}
      <button onclick={reviewShown} title="Put every file shown in the review list">Review all {shown.length}</button>
    {/if}
  </div>
  <ul class="ignored">
    {#each shown as file (file.file_hash)}
      <li>
        <div class="row">
          <span class="date">{ignoredDate(file) ?? "–"}</span>
          <span class="grow name" title={file.path ?? file.file_hash}>
            {file.activity?.name || fileName(file.path) || "unknown file"}
            {#if file.activity}
              <span class="muted">{sportText(file)} · {duration(file.activity.duration_s)} · {fileName(file.path)}</span>
            {/if}
          </span>
          <span class="muted">{REASONS[file.reason]}</span>
          {#if file.reason !== "unreadable"}
            <button onclick={() => review(file)} title="Put it in the review list now, to compare, merge, accept or skip it yourself">Review</button>
          {/if}
          <button onclick={() => allow(file)} title="The auto-import offers it again when it next sees it">Offer again</button>
        </div>
        {#if file.matched}
          <div class="muted verdict">{describeVerdict(file.matched)}</div>
        {/if}
      </li>
    {:else}
      <li class="muted">{ignored.length ? "None match." : "None."}</li>
    {/each}
  </ul>
{/if}

<style>
  .filters {
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
    padding-left: 22px;
  }
  .summary {
    padding-left: 22px;
    gap: 6px;
    align-items: center;
  }
  .ignored {
    list-style: none;
    margin: 0;
    padding: 0 0 0 22px;
    display: grid;
    gap: 4px;
    max-height: 420px;
    overflow: auto;
  }
  .ignored li .row {
    gap: 8px;
    align-items: center;
  }
  .date {
    font-variant-numeric: tabular-nums;
    min-width: 6.5em;
  }
  .name {
    display: grid;
  }
  .verdict {
    font-size: 0.9em;
    padding-left: 8px;
  }
</style>
