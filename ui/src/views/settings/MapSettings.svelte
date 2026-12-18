<script lang="ts">
  // The map styles, one for light mode and one for dark mode (which falls
  // back to light mode's), and their key.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let lightStyle = $state("");
  let darkStyle = $state("");
  let mapKey = $state("");

  const read = async (key: string) => ((await api.settingsGet(key)) as string) ?? "";
  const save = (key: string, value: string) => feedback.run(() => api.settingsSet(key, value), "Saved.");

  onMount(async () => {
    if (!inTauri()) return;
    [lightStyle, darkStyle, mapKey] = await Promise.all([read("map_style_url"), read("map_style_url_dark"), read("map_api_key")]);
  });
</script>

<h3>Maps</h3>
<p class="muted">
  A MapLibre style URL from a hosted provider (MapTiler, Stadia, …) or a self-hosted PMTiles style, with its key. For
  Mapbox, use a style such as <code>mapbox://styles/mapbox/outdoors-v12</code> (or your own,
  <code>mapbox://styles/&lt;user&gt;/&lt;style&gt;</code>) and a public access token (<code>pk.…</code>); it is shown as
  raster tiles. Maps use the style for the colour theme's mode; leave dark mode's empty to use light mode's, and both
  empty for a plain background. Maps pick up changes when next opened.
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Light mode style URL <input bind:value={lightStyle} onchange={() => save("map_style_url", lightStyle)} placeholder="https://…/style.json or mapbox://styles/mapbox/outdoors-v12" /></label>
  <label>Dark mode style URL <input bind:value={darkStyle} onchange={() => save("map_style_url_dark", darkStyle)} placeholder="Same as light mode, e.g. mapbox://styles/mapbox/dark-v11" /></label>
  <label>API key / token <input bind:value={mapKey} onchange={() => save("map_api_key", mapKey)} placeholder="key, or a Mapbox pk.… token" /></label>
</div>
