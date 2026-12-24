<script lang="ts">
  // How files' samples become one value a second: the longest gap
  // between samples that is filled in rather than left as a gap.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { NormaliseOptions } from "../../api/client";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const DEFAULTS: Required<NormaliseOptions> = { max_gap_s: 25 };
  const feedback = new Feedback();
  let options = $state<Required<NormaliseOptions>>({ ...DEFAULTS });

  onMount(async () => {
    if (!inTauri()) return;
    await feedback.run(async () => {
      options = { ...DEFAULTS, ...(await api.normaliseOptionsGet()) };
    });
  });

  function save(change: Partial<NormaliseOptions>) {
    const next = { ...options, ...change };
    feedback.run(async () => {
      await api.normaliseOptionsSet(next);
      options = next;
    }, "Saved.");
  }
</script>

<h3>Reading files</h3>
<p class="muted">
  Activities are stored with one value a second. Watches record less often when little changes (Garmin's smart
  recording) or drop out for a moment; gaps up to this long are filled in by drawing a straight line between the
  samples either side. Longer gaps, such as a paused timer, stay gaps and count as not moving.
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label title="Gaps between samples up to this long are filled in; GoldenCheetah fills up to 25 s">
    Fill gaps up to
    <span class="row">
      <input
        class="num"
        type="number"
        min="1"
        max="300"
        step="1"
        value={options.max_gap_s}
        onchange={(e) => {
          const v = Number((e.target as HTMLInputElement).value);
          if (Number.isFinite(v) && v >= 1 && v <= 300) save({ max_gap_s: v });
        }}
      />
      seconds
    </span>
  </label>
  <p class="muted">
    Applies to files read from now on. To apply it to activities already in the library, select them in the activity
    list, right-click and choose Re-read from file…
  </p>
</div>

<style>
  .num {
    width: 6em;
  }
</style>
