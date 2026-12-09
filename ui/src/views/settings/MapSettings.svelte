<script lang="ts">
  // The map style and its key.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let mapStyle = $state("");
  let mapKey = $state("");

  onMount(async () => {
    if (!inTauri()) return;
    mapStyle = ((await api.settingsGet("map_style_url")) as string) ?? "";
    mapKey = ((await api.settingsGet("map_api_key")) as string) ?? "";
  });
</script>

<h3>Maps</h3>
<p class="muted">
  A MapLibre style URL from a hosted provider (MapTiler, Stadia, …) or a self-hosted PMTiles style, with its key. For
  Mapbox, use a style such as <code>mapbox://styles/mapbox/outdoors-v12</code> (or your own,
  <code>mapbox://styles/&lt;user&gt;/&lt;style&gt;</code>) and a public access token (<code>pk.…</code>); it is shown as
  raster tiles. Leave the URL empty for a plain background. Maps pick up changes when next opened.
</p>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Style URL <input bind:value={mapStyle} onchange={() => feedback.run(() => api.settingsSet("map_style_url", mapStyle), "Saved.")} placeholder="https://…/style.json or mapbox://styles/mapbox/outdoors-v12" /></label>
  <label>API key / token <input bind:value={mapKey} onchange={() => feedback.run(() => api.settingsSet("map_api_key", mapKey), "Saved.")} placeholder="key, or a Mapbox pk.… token" /></label>
</div>
