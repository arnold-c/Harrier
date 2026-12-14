<script lang="ts">
  // How imported files are matched to library activities: by time first,
  // then on the streams both have, and stacked onto them when close enough.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { MatchOptions, MatchStream } from "../../api/client";
  import { scanDuplicatesDialog } from "../../app/import";
  import { STREAMS, STREAM_LABELS } from "../../lib/matching";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const DEFAULTS: Required<MatchOptions> = { auto: true, time_tolerance_s: 60, stream_tolerance_pct: 1, overrides: {} };
  const feedback = new Feedback();
  let options = $state<Required<MatchOptions>>({ ...DEFAULTS });
  let perStream = $state(false);

  onMount(async () => {
    if (!inTauri()) return;
    await feedback.run(async () => {
      options = { ...DEFAULTS, ...(await api.matchOptionsGet()) };
      perStream = Object.keys(options.overrides).length > 0;
    });
  });

  function save(change: Partial<MatchOptions>) {
    const next = { ...options, ...change };
    feedback.run(async () => {
      await api.matchOptionsSet(next);
      options = next;
    }, "Saved.");
  }

  /** A non-negative number typed in a field, or null. */
  function amount(e: Event): number | null {
    const raw = (e.target as HTMLInputElement).value.trim();
    const v = Number(raw);
    return raw !== "" && Number.isFinite(v) && v >= 0 ? v : null;
  }

  /** Sets a stream's own tolerance; an empty field uses the one for every stream. */
  function setOverride(stream: MatchStream, e: Event) {
    const { [stream]: _, ...rest } = options.overrides;
    const v = amount(e);
    save({ overrides: v === null ? rest : { ...rest, [stream]: v } });
  }
</script>

<h3>Matching imported files</h3>
<p class="muted">
  Every import (by hand, from watched folders or GoldenCheetah) looks for a library activity recorded at the same time:
  starts or ends that agree (a recording of the same session, to <strong>stack</strong>), or one starting where the
  other ends (to <strong>extend</strong> it). Recordings of the same session are then compared on the streams both
  have, as the mean difference in percent of the library stream's spread (its 5th to 95th percentile), and on the
  details both hold.
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label class="check" title="Off: every match waits in the review list, or is asked about when importing by hand">
    <input type="checkbox" checked={options.auto} onchange={(e) => save({ auto: (e.target as HTMLInputElement).checked })} />
    Auto-stack close matches onto the library activity
  </label>
  <p class="muted note">
    A file within the tolerances, with no details in conflict and adding no time, is merged into the library activity
    rather than imported: the streams, fields and details that activity lacks are added to it, and nothing there is
    replaced. The file is listed under “files not offered again” with what was measured, where you can review it.
  </p>
  <label title="Starts, ends, or one's end and the other's start this close are the same time">
    Same time within
    <span class="row">
      <input
        class="num"
        type="number"
        min="0"
        step="1"
        value={options.time_tolerance_s}
        onchange={(e) => {
          const v = amount(e);
          if (v !== null) save({ time_tolerance_s: Math.round(v) });
        }}
      />
      seconds
    </span>
  </label>
  <label title="The largest mean difference for each shared stream, in percent of its spread">
    Streams within
    <span class="row">
      <input
        class="num"
        type="number"
        min="0"
        step="0.1"
        value={options.stream_tolerance_pct}
        onchange={(e) => {
          const v = amount(e);
          if (v !== null) save({ stream_tolerance_pct: v });
        }}
      />
      %
    </span>
  </label>
  <label class="check">
    <input
      type="checkbox"
      checked={perStream}
      onchange={(e) => {
        perStream = (e.target as HTMLInputElement).checked;
        if (!perStream && Object.keys(options.overrides).length) save({ overrides: {} });
      }}
    />
    Set tolerances per stream
  </label>
  {#if perStream}
    <div class="streams">
      {#each STREAMS as stream (stream)}
        <label>
          {STREAM_LABELS[stream]}
          <span class="row">
            <input
              class="num"
              type="number"
              min="0"
              step="0.1"
              placeholder={String(options.stream_tolerance_pct)}
              value={options.overrides[stream] ?? ""}
              onchange={(e) => setOverride(stream, e)}
            />
            %
          </span>
        </label>
      {/each}
      <p class="muted">Empty fields use the tolerance for every stream.</p>
    </div>
  {/if}
  <div class="row">
    <button onclick={scanDuplicatesDialog} title="Apply these settings to activities already in the library (also in the File menu)">
      Scan library for duplicates…
    </button>
  </div>
</div>

<style>
  .fields > .check {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .note {
    margin: 0;
    padding-left: 22px;
  }
  .num {
    width: 6em;
  }
  .streams {
    display: grid;
    gap: 6px;
    padding-left: 22px;
  }
  .streams label {
    display: grid;
    grid-template-columns: 138px 1fr;
    gap: 8px;
    align-items: center;
  }
  .streams p {
    margin: 0;
  }
</style>
