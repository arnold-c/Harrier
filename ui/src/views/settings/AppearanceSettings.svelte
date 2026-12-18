<script lang="ts">
  // Which colour theme shows: one for light mode, one for dark mode, and
  // whether to follow the system or always use one of them.
  import { appearance, setAppearance, userThemes } from "../../lib/appearance";
  import { allThemes } from "../../lib/themes";
  import type { Appearance, Scheme } from "../../lib/themes";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  const themes = $derived(allThemes($userThemes));
  const SCHEMES: { scheme: Scheme; label: string }[] = [
    { scheme: "light", label: "Light theme" },
    { scheme: "dark", label: "Dark theme" },
  ];

  function save(patch: Partial<Appearance>) {
    feedback.run(() => setAppearance({ ...$appearance, ...patch }));
  }

  const read = (e: Event) => (e.target as HTMLSelectElement).value;
</script>

<h3>Appearance</h3>
<FeedbackLine {feedback} />
<div class="fields">
  <label>Colours
    <select value={$appearance.mode} onchange={(e) => save({ mode: read(e) as Appearance["mode"] })} title="Follow macOS light and dark mode, or always use one theme">
      <option value="system">Follow the system</option>
      <option value="light">Always light</option>
      <option value="dark">Always dark</option>
    </select>
  </label>
  {#each SCHEMES as s (s.scheme)}
    <label>{s.label}
      <select value={$appearance[s.scheme]} onchange={(e) => save({ [s.scheme]: read(e) })}>
        {#each themes.filter((t) => t.scheme === s.scheme) as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
      </select>
    </label>
  {/each}
</div>
