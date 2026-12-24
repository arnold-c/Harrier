<script lang="ts">
  // Bikes: each one's name, type and dates, and its dated rules, which give
  // bike rides recorded by a device or of a sub-sport the bike. No two
  // bikes may share a name and start within a month. Bikes from bike
  // maintenance wait for review: accept, merge into one of yours, or
  // dismiss.
  import { onMount } from "svelte";
  import { api } from "../../api/client";
  import type { Equipment, EquipmentInput, EquipmentRuleValues } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { dateInput, fromDateInput } from "../../lib/equipment";
  import { equipment, restoreEquipment } from "../../lib/equipment.svelte";
  import { subSportLabel } from "../../lib/format";
  import { SUB_SPORTS } from "../../lib/sports.svelte";
  import { bumpData } from "../../state/context";
  import EquipmentRulesEditor from "./EquipmentRulesEditor.svelte";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let values = $state<EquipmentRuleValues>({ devices: [], sub_sports: [] });
  let open = $state<Record<number, boolean>>({});
  let mergeInto = $state<Record<number, string>>({});
  let newName = $state("");
  let newType = $state("");
  let newBought = $state("");

  onMount(() => {
    feedback.run(async () => {
      await restoreEquipment();
      values = await api.equipmentRuleValues();
    });
  });

  const own = $derived(equipment.all.filter((b) => !b.review));
  const read = (e: Event) => (e.target as HTMLInputElement).value;
  const input = (b: Equipment): EquipmentInput => ({
    name: b.name,
    equipment_type: b.equipment_type,
    purchased_at: b.purchased_at,
    retired_at: b.retired_at,
  });

  /** Saves a change to a bike; rides outside its new dates lose it. */
  function change(b: Equipment, update: Partial<EquipmentInput>) {
    feedback.run(async () => {
      try {
        await api.updateEquipment(b.id, { ...input(b), ...update });
      } finally {
        await restoreEquipment();
      }
      bumpData();
    }, "Saved.");
  }

  function add() {
    if (!newName.trim()) return;
    feedback.run(async () => {
      await api.createEquipment({ name: newName, equipment_type: newType, purchased_at: fromDateInput(newBought), retired_at: null });
      newName = "";
      newType = "";
      newBought = "";
      await restoreEquipment();
    }, "Bike added.");
  }

  async function remove(b: Equipment) {
    const ask = `Delete “${b.name}”? Its rides lose it here; bike maintenance keeps its own copy, and the link will not bring it back.`;
    if (!(await askConfirm(ask, { action: "Delete", danger: true }))) return;
    feedback.run(async () => {
      await api.deleteEquipment(b.id);
      await restoreEquipment();
      bumpData();
    }, "Bike deleted.");
  }

  const review = (f: () => Promise<unknown>, ok: string) =>
    feedback.run(async () => {
      await f();
      await restoreEquipment();
      bumpData();
    }, ok);

  async function dismiss(b: Equipment) {
    if (!(await askConfirm(`Dismiss “${b.name}”? It is deleted here and not created again; bike maintenance keeps it.`, { action: "Dismiss" }))) return;
    review(() => api.dismissEquipment(b.id), "Bike dismissed.");
  }

  function apply() {
    feedback.run(async () => {
      const n = await api.applyEquipmentRules();
      feedback.message = n === 0 ? "No unassigned rides match a rule." : `Gave ${n} ${n === 1 ? "ride" : "rides"} a bike.`;
      if (n > 0) bumpData();
    });
  }
</script>

<h3>Bikes</h3>
<FeedbackLine {feedback} />
<p class="muted">
  Bike rides can be given a bike in the activity's header. A bike's rules give it the rides recorded by a device or of a
  sub-sport between two dates, such as a trainer for indoor cycling each winter, as they enter the library. A ride two bikes'
  rules claim equally is left for you. Two bikes cannot share a name and start (purchase, else creation) within a month.
</p>
<datalist id="bike-types">
  {#each SUB_SPORTS.bike as t (t)}<option value={t}>{subSportLabel(t)}</option>{/each}
</datalist>
<table class="bikes">
  <thead>
    <tr><th>Bike</th><th>Type</th><th>Bought</th><th>Retired</th><th></th></tr>
  </thead>
  <tbody>
    {#each equipment.all as b (b.id)}
      <tr>
        <td>
          <input class="name" aria-label={`Name of ${b.name}`} value={b.name} onchange={(e) => change(b, { name: read(e) })} />
          {#if b.review}<span class="chip review" title="From bike maintenance: accept, merge or dismiss">To review</span>{/if}
        </td>
        <td><input class="type" aria-label={`Type of ${b.name}`} list="bike-types" value={b.equipment_type} onchange={(e) => change(b, { equipment_type: read(e) })} /></td>
        <td><input type="date" aria-label={`When ${b.name} was bought`} value={dateInput(b.purchased_at)} onchange={(e) => change(b, { purchased_at: fromDateInput(read(e)) })} /></td>
        <td><input type="date" aria-label={`When ${b.name} was retired`} value={dateInput(b.retired_at)} onchange={(e) => change(b, { retired_at: fromDateInput(read(e)) })} /></td>
        <td class="actions">
          {#if b.review}
            <button onclick={() => review(() => api.acceptEquipment(b.id), `Accepted ${b.name}.`)}>Accept</button>
            {#if own.length}
              <select aria-label="Merge into" bind:value={mergeInto[b.id]}>
                <option value="">Merge into…</option>
                {#each own as o (o.id)}<option value={String(o.id)}>{o.name}</option>{/each}
              </select>
              <button disabled={!mergeInto[b.id]} onclick={() => review(() => api.mergeEquipment(b.id, Number(mergeInto[b.id])), `Merged ${b.name}.`)}>Merge</button>
            {/if}
            <button class="danger" onclick={() => dismiss(b)}>Dismiss…</button>
          {:else}
            <button onclick={() => (open = { ...open, [b.id]: !open[b.id] })} aria-expanded={!!open[b.id]}>Rules</button>
            <button class="danger" onclick={() => remove(b)}>Delete…</button>
          {/if}
        </td>
      </tr>
      {#if open[b.id]}
        <tr><td colspan="5"><EquipmentRulesEditor item={b} {values} /></td></tr>
      {/if}
    {/each}
  </tbody>
</table>
<div class="row add">
  <span>Add a bike</span>
  <input aria-label="Name of the new bike" placeholder="e.g. Druid" bind:value={newName} onkeydown={(e) => e.key === "Enter" && add()} />
  <input class="type" aria-label="Type of the new bike" list="bike-types" placeholder="type" bind:value={newType} />
  <label>bought <input type="date" bind:value={newBought} /></label>
  <button onclick={add} disabled={!newName.trim()}>Add</button>
  <span class="grow"></span>
  <button onclick={apply} title="Give unassigned bike rides the bike their rules choose">Apply rules to unassigned rides</button>
</div>

<style>
  .bikes {
    width: 100%;
  }
  .bikes td {
    vertical-align: middle;
  }
  .name {
    width: 11em;
  }
  .type {
    width: 9em;
  }
  .review {
    border: 1px solid var(--accent);
    color: var(--accent);
    margin-left: 4px;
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
