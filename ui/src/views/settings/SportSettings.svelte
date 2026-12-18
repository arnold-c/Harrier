<script lang="ts">
  // Sports: each one's name, colour and sub-sports, the user's own sports
  // (each counting as a built-in sport for metrics, thresholds and zones),
  // and built-in sports hidden from the pickers. Colours show as they are
  // picked and save when the picker closes.
  import { api } from "../../api/client";
  import type { Sport } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { subSportKey, subSportLabel } from "../../lib/format";
  import {
    BUILTIN_SPORTS,
    DEFAULT_SPORT_LABELS,
    addCustomSport,
    isBuiltinSport,
    removeCustomSport,
    resetBuiltin,
    updateCustomSport,
    withBuiltinChange,
    withSubSport,
    withSubSports,
  } from "../../lib/sports";
  import type { SportDef, SportSettings } from "../../lib/sports";
  import { SPORT_LABELS, applySportSettings, saveSports, sports } from "../../lib/sports.svelte";
  import { bumpData } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();

  let newLabel = $state("");
  let newBase = $state<Sport>("other");
  let newColour = $state("#6c8ebf");
  /** Sub-sport names being typed, by sport key. */
  let typing = $state<Record<string, string>>({});

  const save = (next: SportSettings, ok = "Saved.") => feedback.run(() => saveSports(next), ok);

  /** The settings with a sport's colour or name changed. */
  function changed(d: SportDef, change: { colour?: string; label?: string }): SportSettings {
    return isBuiltinSport(d.key) ? withBuiltinChange(sports.settings, d.key, change) : updateCustomSport(sports.settings, d.key, change);
  }

  const read = (e: Event) => (e.target as HTMLInputElement).value;

  function addSub(d: SportDef) {
    const sub = subSportKey(typing[d.key] ?? "");
    if (!sub) return;
    typing = { ...typing, [d.key]: "" };
    save(withSubSports(sports.settings, d.key, withSubSport(d.sub_sports, sub, true)));
  }

  function removeSub(d: SportDef, sub: string) {
    save(withSubSports(sports.settings, d.key, withSubSport(d.sub_sports, sub, false)));
  }

  function addSport() {
    if (!newLabel.trim()) return;
    const { settings } = addCustomSport(sports.settings, newLabel, newBase, newColour);
    newLabel = "";
    save(settings, "Sport added.");
  }

  /** Deletes one of the user's own sports; its activities become their built-in sport again. */
  async function deleteSport(d: SportDef) {
    await feedback.run(async () => {
      const all = await api.listActivities({
        text: null,
        sports: [d.base],
        sub_sports: [],
        rpes: [],
        workout_zones: [],
        workout_code: null,
        from: null,
        to: null,
        limit: null,
        offset: null,
        tests_only: false,
        unconfirmed_segments_only: false,
      });
      const used = all.filter((a) => a.custom_sport === d.key);
      const becomes = SPORT_LABELS[d.base];
      const ask = used.length
        ? `Delete the sport “${d.label}”? Its ${used.length} ${used.length === 1 ? "activity becomes" : "activities become"} ${becomes} again.`
        : `Delete the sport “${d.label}”?`;
      if (!(await askConfirm(ask, { action: "Delete", danger: true }))) return;
      for (const a of used) await api.updateActivity(a.id, { custom_sport: null });
      await saveSports(removeCustomSport(sports.settings, d.key));
      if (used.length) bumpData();
    }, "Sport deleted.");
  }

  const isChanged = (d: SportDef) => isBuiltinSport(d.key) && sports.settings.builtin[d.key] !== undefined;
</script>

<h3>Sports</h3>
<FeedbackLine {feedback} />
<p class="muted">
  Your own sports count as a built-in sport for metrics, thresholds and zones. Built-in sports cannot be deleted, as
  activities and thresholds name them; hide one to leave it out of the sport pickers. Sub-sports listed here are
  offered when choosing one; any other can still be typed.
</p>
<table class="sports">
  <thead>
    <tr><th>Colour</th><th>Sport</th><th>Counts as</th><th>Sub-sports</th><th></th></tr>
  </thead>
  <tbody>
    {#each sports.all as d (d.key)}
      <tr class:hidden-sport={d.hidden}>
        <td>
          <input
            type="color"
            aria-label={`Colour of ${d.label}`}
            value={d.colour}
            oninput={(e) => applySportSettings(changed(d, { colour: read(e) }))}
            onchange={(e) => save(changed(d, { colour: read(e) }))}
          />
        </td>
        <td>
          <input
            class="name"
            aria-label={`Name of ${d.label}`}
            value={d.label}
            placeholder={isBuiltinSport(d.key) ? DEFAULT_SPORT_LABELS[d.key] : ""}
            onchange={(e) => save(changed(d, { label: read(e) }))}
          />
          {#if d.hidden}<span class="muted">hidden</span>{/if}
        </td>
        <td>
          {#if d.builtin}
            <span class="muted">Built-in</span>
          {:else}
            <select
              aria-label={`What ${d.label} counts as`}
              value={d.base}
              onchange={(e) => save(updateCustomSport(sports.settings, d.key, { base: (e.target as HTMLSelectElement).value as Sport }))}
            >
              {#each BUILTIN_SPORTS as s (s)}<option value={s}>{SPORT_LABELS[s]}</option>{/each}
            </select>
          {/if}
        </td>
        <td class="subs">
          {#each d.sub_sports as sub (sub)}
            <span class="sub">
              {subSportLabel(sub)}
              <button class="x" title={`Stop offering ${subSportLabel(sub)}`} onclick={() => removeSub(d, sub)}>×</button>
            </span>
          {/each}
          <input
            class="add-sub"
            aria-label={`Add a sub-sport to ${d.label}`}
            placeholder="Add…"
            value={typing[d.key] ?? ""}
            oninput={(e) => (typing = { ...typing, [d.key]: read(e) })}
            onkeydown={(e) => e.key === "Enter" && addSub(d)}
            onblur={() => addSub(d)}
          />
        </td>
        <td class="actions">
          {#if isBuiltinSport(d.key)}
            {@const key = d.key}
            <button onclick={() => save(withBuiltinChange(sports.settings, key, { hidden: !d.hidden }))} title={d.hidden ? "Offer it in the sport pickers again" : "Leave it out of the sport pickers"}>
              {d.hidden ? "Show" : "Hide"}
            </button>
            {#if isChanged(d)}
              <button onclick={() => save(resetBuiltin(sports.settings, key))} title="Its default name, colour and sub-sports">Reset</button>
            {/if}
          {:else}
            <button class="danger" onclick={() => deleteSport(d)}>Delete…</button>
          {/if}
        </td>
      </tr>
    {/each}
  </tbody>
</table>
<div class="row add">
  <span>Add a sport</span>
  <input aria-label="Name of the new sport" placeholder="e.g. Kayak" bind:value={newLabel} onkeydown={(e) => e.key === "Enter" && addSport()} />
  <label>
    counting as
    <select aria-label="What the new sport counts as" bind:value={newBase}>
      {#each BUILTIN_SPORTS as s (s)}<option value={s}>{SPORT_LABELS[s]}</option>{/each}
    </select>
  </label>
  <input type="color" aria-label="Colour of the new sport" bind:value={newColour} />
  <button onclick={addSport} disabled={!newLabel.trim()}>Add</button>
</div>

<style>
  .sports {
    width: 100%;
  }
  .sports td {
    vertical-align: middle;
  }
  .name {
    width: 9em;
  }
  .hidden-sport .name,
  .hidden-sport .subs {
    opacity: 0.55;
  }
  input[type="color"] {
    width: 34px;
    height: 24px;
    padding: 0 2px;
  }
  .subs {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    align-items: center;
  }
  .sub {
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0 0 0 6px;
    white-space: nowrap;
  }
  .x {
    border: none;
    background: none;
    padding: 0 4px;
    cursor: pointer;
  }
  .add-sub {
    width: 7em;
  }
  .actions {
    white-space: nowrap;
  }
  .add {
    gap: 6px;
    align-items: center;
    margin-top: 8px;
    flex-wrap: wrap;
  }
</style>
