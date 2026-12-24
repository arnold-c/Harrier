<script lang="ts">
  // Equipment: a section for each sport with equipment, bikes first and the
  // rest alphabetically, listing each item's name, category, type and
  // dates, and its dated rules, which give activities of its sport recorded
  // by a device or of a sub-sport the item. The bike maintenance link sits
  // under the bikes. No two items of a sport and category may share a name
  // and start within a month. Bikes from bike maintenance wait for review:
  // accept, merge into one of yours, or dismiss.
  import { onMount } from "svelte";
  import { api, inTauri } from "../../api/client";
  import type { Equipment, EquipmentInput, Sport } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { BIKE_CATEGORY, bikeFirst, categoryLabel, categorySuggestions, dateInput, fromDateInput } from "../../lib/equipment";
  import { equipment, restoreEquipment } from "../../lib/equipment.svelte";
  import { subSportLabel } from "../../lib/format";
  import { BUILTIN_SPORTS } from "../../lib/sports";
  import { SPORT_LABELS, SUB_SPORTS } from "../../lib/sports.svelte";
  import { bumpData, showEquipmentInList } from "../../state/context";
  import BikeLinkSettings from "./BikeLinkSettings.svelte";
  import EquipmentRulesEditor from "./EquipmentRulesEditor.svelte";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  const feedback = new Feedback();
  let open = $state<Record<number, boolean>>({});
  let mergeInto = $state<Record<number, string>>({});
  let newName = $state("");
  let newSport = $state<Sport>("bike");
  let newCategory = $state(BIKE_CATEGORY);
  let newType = $state("");
  let newBought = $state("");

  onMount(() => {
    feedback.run(async () => {
      await restoreEquipment();
      if (inTauri()) {
        const shown = await api.settingsGet("activity_list_equipment");
        if (typeof shown === "boolean") showEquipmentInList.set(shown);
      }
    });
  });

  /** The sports with equipment, bikes first, then alphabetically. */
  const sections = $derived([...new Set(equipment.all.map((e) => e.sport))].sort(bikeFirst));
  const ofSport = (sport: Sport) => equipment.all.filter((e) => e.sport === sport);
  /** The athlete's own items an item from bike maintenance can be merged into. */
  const mergeTargets = (e: Equipment) =>
    equipment.all.filter((o) => !o.review && o.id !== e.id && o.sport === e.sport && o.category === e.category);
  const read = (e: Event) => (e.target as HTMLInputElement).value;
  const input = (e: Equipment): EquipmentInput => ({
    name: e.name,
    sport: e.sport,
    category: e.category,
    equipment_type: e.equipment_type,
    purchased_at: e.purchased_at,
    retired_at: e.retired_at,
  });

  /** Saves a change to an item; activities outside its new dates lose it. */
  function change(e: Equipment, update: Partial<EquipmentInput>) {
    feedback.run(async () => {
      try {
        await api.updateEquipment(e.id, { ...input(e), ...update });
      } finally {
        await restoreEquipment();
      }
      bumpData();
    }, "Saved.");
  }

  function chooseSport(sport: Sport) {
    newSport = sport;
    newCategory = categorySuggestions(equipment.all, sport)[0] ?? "";
  }

  function add() {
    if (!newName.trim() || !newCategory.trim()) return;
    feedback.run(async () => {
      await api.createEquipment({
        name: newName,
        sport: newSport,
        category: newCategory,
        equipment_type: newType,
        purchased_at: fromDateInput(newBought),
        retired_at: null,
      });
      newName = "";
      newType = "";
      newBought = "";
      await restoreEquipment();
    }, "Added.");
  }

  async function remove(e: Equipment) {
    const link = e.sport === "bike" && e.category === BIKE_CATEGORY ? "; bike maintenance keeps its own copy, and the link will not bring it back" : "";
    if (!(await askConfirm(`Delete “${e.name}”? Its activities lose it here${link}.`, { action: "Delete", danger: true }))) return;
    feedback.run(async () => {
      await api.deleteEquipment(e.id);
      await restoreEquipment();
      bumpData();
    }, "Deleted.");
  }

  const review = (f: () => Promise<unknown>, ok: string) =>
    feedback.run(async () => {
      await f();
      await restoreEquipment();
      bumpData();
    }, ok);

  async function dismiss(e: Equipment) {
    if (!(await askConfirm(`Dismiss “${e.name}”? It is deleted here and not created again; bike maintenance keeps it.`, { action: "Dismiss" }))) return;
    review(() => api.dismissEquipment(e.id), "Dismissed.");
  }

  function apply() {
    feedback.run(async () => {
      const n = await api.applyEquipmentRules();
      feedback.message = n === 0 ? "No activity with an empty slot matches a rule." : `Gave ${n} ${n === 1 ? "activity" : "activities"} equipment.`;
      if (n > 0) bumpData();
    });
  }

  function showInList(shown: boolean) {
    showEquipmentInList.set(shown);
    if (inTauri()) feedback.run(() => api.settingsSet("activity_list_equipment", shown), "Saved.");
  }
</script>

<h3>Equipment</h3>
<FeedbackLine {feedback} />
<p class="muted">
  Equipment belongs to a sport, and an activity of that sport can have one item of each category, such as skis, boots and
  poles, picked in its header. Your own sports use the equipment of the sport they count as. An item's rules give it the
  activities recorded by a device or of a sub-sport between two dates, such as a trainer for indoor cycling each winter, as
  they enter the library; an activity two items of a category claim equally is left for you. Two items of a sport and
  category cannot share a name and start (purchase, else creation) within a month.
</p>

{#each sections as sport (sport)}
  {@const types = `equipment-types-${sport}`}
  {@const categories = `equipment-categories-${sport}`}
  <section class="sport">
    <h4>{SPORT_LABELS[sport]}</h4>
    <datalist id={types}>
      {#each SUB_SPORTS[sport] ?? [] as t (t)}<option value={t}>{subSportLabel(t)}</option>{/each}
    </datalist>
    <datalist id={categories}>
      {#each categorySuggestions(equipment.all, sport) as c (c)}<option value={c}>{categoryLabel(c)}</option>{/each}
    </datalist>
    <table class="items">
      <thead>
        <tr><th>Item</th><th>Category</th><th>Type</th><th>Bought</th><th>Retired</th><th></th></tr>
      </thead>
      <tbody>
        {#each ofSport(sport) as e (e.id)}
          <tr>
            <td>
              <input class="name" aria-label={`Name of ${e.name}`} value={e.name} onchange={(ev) => change(e, { name: read(ev) })} />
              {#if e.review}<span class="chip review" title="From bike maintenance: accept, merge or dismiss">To review</span>{/if}
            </td>
            <td><input class="category" aria-label={`Category of ${e.name}`} list={categories} value={e.category} onchange={(ev) => change(e, { category: read(ev) })} /></td>
            <td><input class="type" aria-label={`Type of ${e.name}`} list={types} value={e.equipment_type} onchange={(ev) => change(e, { equipment_type: read(ev) })} /></td>
            <td><input type="date" aria-label={`When ${e.name} was bought`} value={dateInput(e.purchased_at)} onchange={(ev) => change(e, { purchased_at: fromDateInput(read(ev)) })} /></td>
            <td><input type="date" aria-label={`When ${e.name} was retired`} value={dateInput(e.retired_at)} onchange={(ev) => change(e, { retired_at: fromDateInput(read(ev)) })} /></td>
            <td class="actions">
              {#if e.review}
                {@const targets = mergeTargets(e)}
                <button onclick={() => review(() => api.acceptEquipment(e.id), `Accepted ${e.name}.`)}>Accept</button>
                {#if targets.length}
                  <select aria-label="Merge into" bind:value={mergeInto[e.id]}>
                    <option value="">Merge into…</option>
                    {#each targets as o (o.id)}<option value={String(o.id)}>{o.name}</option>{/each}
                  </select>
                  <button disabled={!mergeInto[e.id]} onclick={() => review(() => api.mergeEquipment(e.id, Number(mergeInto[e.id])), `Merged ${e.name}.`)}>Merge</button>
                {/if}
                <button class="danger" onclick={() => dismiss(e)}>Dismiss…</button>
              {:else}
                <button onclick={() => (open = { ...open, [e.id]: !open[e.id] })} aria-expanded={!!open[e.id]}>Rules</button>
                <button class="danger" onclick={() => remove(e)}>Delete…</button>
              {/if}
            </td>
          </tr>
          {#if open[e.id]}
            <tr><td colspan="6"><EquipmentRulesEditor item={e} /></td></tr>
          {/if}
        {/each}
      </tbody>
    </table>
    {#if sport === "bike"}
      <div class="link"><BikeLinkSettings /></div>
    {/if}
  </section>
{/each}

<div class="row add">
  <span>Add</span>
  <select aria-label="Sport of the new item" value={newSport} onchange={(e) => chooseSport((e.target as HTMLSelectElement).value as Sport)}>
    {#each BUILTIN_SPORTS as s (s)}<option value={s}>{SPORT_LABELS[s]}</option>{/each}
  </select>
  <input class="category" aria-label="Category of the new item" list="equipment-new-categories" placeholder="category" bind:value={newCategory} />
  <datalist id="equipment-new-categories">
    {#each categorySuggestions(equipment.all, newSport) as c (c)}<option value={c}>{categoryLabel(c)}</option>{/each}
  </datalist>
  <input class="name" aria-label="Name of the new item" placeholder="e.g. Druid" bind:value={newName} onkeydown={(e) => e.key === "Enter" && add()} />
  <input class="type" aria-label="Type of the new item" list="equipment-new-types" placeholder="type" bind:value={newType} />
  <datalist id="equipment-new-types">
    {#each SUB_SPORTS[newSport] ?? [] as t (t)}<option value={t}>{subSportLabel(t)}</option>{/each}
  </datalist>
  <label>bought <input type="date" bind:value={newBought} /></label>
  <button onclick={add} disabled={!newName.trim() || !newCategory.trim()}>Add</button>
</div>
<div class="row add">
  <label class="check" title="Each activity's equipment beside its time in the Activities list">
    <input type="checkbox" checked={$showEquipmentInList} onchange={(e) => showInList((e.target as HTMLInputElement).checked)} />
    Show equipment in the activity list
  </label>
  <span class="grow"></span>
  <button onclick={apply} title="Fill activities' empty equipment slots with the items their rules choose">Apply rules to activities without equipment</button>
</div>

{#if !sections.includes("bike")}
  <div class="link"><BikeLinkSettings /></div>
{/if}

<style>
  .sport {
    margin-top: 12px;
  }
  .sport h4 {
    margin: 0 0 4px;
  }
  .items {
    width: 100%;
  }
  .items td {
    vertical-align: middle;
  }
  .name {
    width: 11em;
  }
  .category,
  .type {
    width: 8em;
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
  .link {
    margin: 8px 0 0 12px;
  }
</style>
