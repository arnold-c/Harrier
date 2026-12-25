<script lang="ts">
  // Which kind of zones each sport uses first, for time in zones and
  // training load. The zones themselves are dated, on the Athlete tab.
  // Every change saves, unless two rows are for the same sport and
  // sub-sport, which is said until one is changed.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { Sport, ZoneKind } from "../../api/client";
  import { saveAthlete } from "../../app/athlete";
  import { SPORT_LABELS } from "../../lib/format";
  import { PLACES, fromRows, newRow, priorityRows } from "../../lib/zone-priority";
  import type { PriorityRow } from "../../lib/zone-priority";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const KINDS: { kind: ZoneKind; label: string }[] = [
    { kind: "power", label: "Power" },
    { kind: "pace", label: "Pace" },
    { kind: "hr", label: "Heart rate" },
  ];
  const ORDINALS = ["1st", "2nd", "3rd"];

  const feedback = new Feedback();
  let rows = $state<PriorityRow[] | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    await feedback.run(async () => {
      rows = priorityRows((await api.athleteGet()).zone_priorities);
    });
  });

  function save() {
    if (!rows) return;
    const zone_priorities = fromRows(rows);
    if (typeof zone_priorities === "string") {
      feedback.error = zone_priorities;
      return;
    }
    feedback.run(() => saveAthlete({ zone_priorities }), "Saved.");
  }

  /** A row for the first sport without one of its own, else for running. */
  function addRow() {
    if (!rows) return;
    const sports = Object.keys(SPORT_LABELS) as Sport[];
    const free = sports.find((s) => !rows!.some((r) => r.sport === s && !r.sub_sport));
    rows.push(newRow(free ?? "run"));
    save();
  }

  function removeRow(i: number) {
    rows?.splice(i, 1);
    save();
  }
</script>

<h3>Zone priority</h3>
<p class="muted">
  Time in zones and training load use the first of these an activity has data and zones for (for load: power TSS, pace rTSS or
  hrTSS). A sport's row beats the all-sports one, and a sub-sport's beats its sport's. Leave a kind out of a sport's row to switch it
  off for that sport. The zones themselves, by date, are on the Athlete tab.
</p>
<FeedbackLine {feedback} />
{#if rows}
  <table>
    <thead>
      <tr><th>Sport</th><th>Sub-sport</th>{#each ORDINALS as o (o)}<th>{o}</th>{/each}<th></th></tr>
    </thead>
    <tbody>
      {#each rows as row, i (i)}
        <tr>
          <td>
            {#if row.sport === null}All sports{:else}
              <select bind:value={row.sport} onchange={save} aria-label="Sport">
                {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k as Sport}>{l}</option>{/each}
              </select>
            {/if}
          </td>
          <td>
            {#if row.sport !== null}
              <input
                class="sub"
                value={row.sub_sport ?? ""}
                oninput={(e) => (row.sub_sport = (e.target as HTMLInputElement).value || null)}
                onchange={save}
                placeholder="any"
                aria-label="Sub-sport"
              />
            {/if}
          </td>
          {#each Array.from({ length: PLACES }, (_, p) => p) as p (p)}
            <td>
              <select bind:value={row.kinds[p]} onchange={save} aria-label={`${ORDINALS[p]} choice`}>
                <option value="">–</option>
                {#each KINDS as k (k.kind)}<option value={k.kind}>{k.label}</option>{/each}
              </select>
            </td>
          {/each}
          <td>{#if row.sport !== null}<button onclick={() => removeRow(i)} title="Remove" aria-label="Remove">✕</button>{/if}</td>
        </tr>
      {/each}
    </tbody>
  </table>
  <div class="row"><button onclick={addRow}>Add sport</button></div>
{/if}

<style>
  .sub {
    width: 8em;
  }
  table {
    align-self: flex-start;
  }
</style>
