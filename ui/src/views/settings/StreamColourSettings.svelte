<script lang="ts">
  // Colours of data streams in every plot, map legend and chart script; a
  // plot tile can colour its own streams otherwise. Fields read from files
  // (such as Stryd's) can be added by name.
  import type { StreamKey } from "../../api/bindings";
  import { PLOT_CHANNELS, defaultStreamColour } from "../../charts/util";
  import { previewStreamColours, saveStreamColours, streamColours, withStreamColour } from "../../lib/stream-colours";
  import StreamColours from "../../layout/StreamColours.svelte";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let field = $state("");

  /** The plottable channels, then any field given a colour. */
  const keys = $derived<StreamKey[]>([...PLOT_CHANNELS, ...Object.keys($streamColours).filter((k) => !(PLOT_CHANNELS as readonly string[]).includes(k))]);

  const save = (next: Record<string, string>) => feedback.run(() => saveStreamColours(next), "Saved.");

  function addField() {
    const key = field.trim();
    if (!key) return;
    field = "";
    save(withStreamColour($streamColours, key, defaultStreamColour(key)));
  }
</script>

<h3>Stream colours</h3>
<FeedbackLine {feedback} />
<p class="muted">Used by every plot; a plot tile can colour its streams otherwise in its settings.</p>
<StreamColours {keys} value={$streamColours} fallback={defaultStreamColour} onchange={save} onpreview={previewStreamColours} />
<div class="row add">
  <span>Colour a field from files</span>
  <input aria-label="Field name" placeholder="e.g. stance_time" bind:value={field} onkeydown={(e) => e.key === "Enter" && addField()} />
  <button onclick={addField} disabled={!field.trim()}>Add</button>
</div>

<style>
  .add {
    gap: 6px;
    align-items: center;
    margin-top: 8px;
  }
</style>
