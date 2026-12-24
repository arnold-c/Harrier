<script lang="ts">
  // One item's dated rules: activities of its sport recorded by a device
  // or of a sub-sport between two dates get the item as they enter the
  // library.
  import { onMount } from "svelte";
  import { api } from "../../api/client";
  import type { Equipment, EquipmentRule, EquipmentRuleValues, RuleKind } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { dateInput, fromDateInput, ruleCurrent, ruleLabel } from "../../lib/equipment";
  import { subSportLabel } from "../../lib/format";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";

  let { item }: { item: Equipment } = $props();

  const feedback = new Feedback();
  let rules = $state<EquipmentRule[]>([]);
  let values = $state<EquipmentRuleValues>({ devices: [], sub_sports: [] });
  let kind = $state<RuleKind>("sub_sport");
  let value = $state("");
  let from = $state("");
  let until = $state("");

  const load = async () => {
    rules = await api.equipmentRules(item.id);
  };
  onMount(() =>
    void feedback.run(async () => {
      values = await api.equipmentRuleValues(item.sport);
      await load();
    }),
  );

  const options = $derived(kind === "device" ? values.devices : values.sub_sports);

  function add() {
    if (!value.trim()) return;
    feedback.run(async () => {
      await api.createEquipmentRule(item.id, { kind, value, valid_from: fromDateInput(from), valid_until: fromDateInput(until) });
      value = "";
      from = "";
      until = "";
      await load();
    }, "Rule added.");
  }

  /** Ends a rule today; the activities it gave the item keep it. */
  function end(rule: EquipmentRule) {
    feedback.run(async () => {
      await api.updateEquipmentRule(rule.id, { ...rule, valid_until: fromDateInput(dateInput(new Date().toISOString())) });
      await load();
    }, `Ended the rule for ${ruleLabel(rule)}.`);
  }

  async function remove(rule: EquipmentRule) {
    if (!(await askConfirm(`Delete the rule for ${ruleLabel(rule)}? Activities it gave the item keep it.`, { action: "Delete", danger: true }))) return;
    feedback.run(async () => {
      await api.deleteEquipmentRule(rule.id);
      await load();
    }, "Rule deleted.");
  }
</script>

<div class="rules">
  <FeedbackLine {feedback} />
  {#if rules.length}
    <table>
      <thead><tr><th>Claims activities by</th><th>From</th><th>Until</th><th></th></tr></thead>
      <tbody>
        {#each rules as rule (rule.id)}
          <tr class:muted={!ruleCurrent(rule)}>
            <td>{ruleLabel(rule)}</td>
            <td>{dateInput(rule.valid_from) || "always"}</td>
            <td>{dateInput(rule.valid_until) || "open"}</td>
            <td class="actions">
              {#if ruleCurrent(rule)}<button onclick={() => end(rule)} title="Stop it claiming activities from today">End today</button>{/if}
              <button class="danger" onclick={() => remove(rule)}>Delete…</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="muted">No rules: activities get this item only by hand.</p>
  {/if}
  <div class="row add">
    <select aria-label="What the rule claims activities by" bind:value={kind}>
      <option value="sub_sport">Sub-sport</option>
      <option value="device">Recording device</option>
    </select>
    <input
      aria-label={kind === "device" ? "Device" : "Sub-sport"}
      list={`equipment-rule-values-${item.id}`}
      placeholder={kind === "device" ? "e.g. Edge 840" : "e.g. indoor_cycling"}
      bind:value
      onkeydown={(e) => e.key === "Enter" && add()}
    />
    <datalist id={`equipment-rule-values-${item.id}`}>
      {#each options as o (o)}<option value={o}>{kind === "sub_sport" ? subSportLabel(o) : o}</option>{/each}
    </datalist>
    <label>from <input type="date" bind:value={from} /></label>
    <label>until <input type="date" bind:value={until} /></label>
    <button onclick={add} disabled={!value.trim()}>Add rule</button>
  </div>
</div>

<style>
  .rules {
    padding: 4px 0 8px 12px;
  }
  .add {
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
    margin-top: 6px;
  }
  .actions {
    white-space: nowrap;
  }
</style>
