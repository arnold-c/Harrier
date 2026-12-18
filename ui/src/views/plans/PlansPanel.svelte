<script lang="ts">
  // The manual planner: plans in use with their progress, making a plan
  // from a template (from a start date or ending on an event), the template
  // library, and the capacity forecast under the calendar. A plan or
  // template opens in its editor in place of the lists. Built-in templates
  // are read-only; a plan keeps its own copy of its template and saves back
  // only as a new template, or over its own custom one when asked. A plan's
  // strength sessions export to openGym or Liftosaur from this week on.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Event, LibraryWorkout, LiftingApp, PlanTemplate, PlanView } from "../../api/bindings";
  import { askConfirm, notify, tell } from "../../lib/ask";
  import { saveFile } from "../../lib/dialog";
  import {
    LIFTING_APPS,
    liftingFileName,
    liftingSummary,
    newSpec,
    startForEnd,
    today,
    type PlanAction,
    type PlanDraft,
  } from "../../lib/plans";
  import { bumpData, dataVersion } from "../../state/context";
  import PlanForecast from "../plan/PlanForecast.svelte";
  import PlanEditor from "./PlanEditor.svelte";

  let plans = $state<PlanView[]>([]);
  let templates = $state<PlanTemplate[]>([]);
  let workouts = $state<LibraryWorkout[]>([]);
  let events = $state<Event[]>([]);
  let error = $state<string | null>(null);

  let applyTemplate = $state("");
  let applyName = $state("");
  let applyStart = $state(today());
  let applyEvent = $state<number | "">("");

  type Editing =
    | { kind: "plan"; view: PlanView }
    | { kind: "template"; template: PlanTemplate };
  let editing = $state<Editing | null>(null);

  async function reload() {
    if (!inTauri()) return;
    try {
      [plans, templates, workouts, events] = await Promise.all([
        api.plansList(),
        api.planTemplatesList(),
        api.workoutsList(),
        api.eventsList(today(), null),
      ]);
      if (!applyTemplate && templates.length) applyTemplate = templates[0].id;
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    reload();
  });

  const races = $derived(events.filter((e) => e.kind === "race" || e.kind === "target"));
  const templateName = (id: string | null | undefined) => templates.find((t) => t.id === id)?.spec.name ?? id ?? "none";

  async function apply() {
    try {
      const v = await api.plansApply(
        applyTemplate,
        applyName.trim() || null,
        applyEvent === "" ? applyStart : null,
        applyEvent === "" ? null : applyEvent,
      );
      notify(`Planned ${v.planned} workouts, ${v.plan.start} to ${v.end}.`);
      applyName = "";
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function removePlan(v: PlanView) {
    if (!(await askConfirm(`Delete “${v.plan.name}” and its workouts still to do?`, { action: "Delete", danger: true }))) return;
    try {
      await api.plansDelete(v.plan.id!);
      bumpData();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Writes the plan's strength sessions from this week on as a file `app` imports. */
  async function exportLifting(v: PlanView, app: LiftingApp) {
    try {
      const label = LIFTING_APPS.find((a) => a.app === app)?.label ?? app;
      const path = await saveFile(`${label} plan`, ["json"], liftingFileName(v.plan.name, app));
      if (!path) return;
      const r = await api.planExportLifting(v.plan.id!, app, today(), path);
      await tell(`Exported “${v.plan.name}” for ${label}`, liftingSummary(r, app));
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function saveAsTemplate(v: PlanView, overwrite: boolean, name: string | null = null) {
    const t = await api.plansSaveAsTemplate(v.plan.id!, name, overwrite);
    notify(overwrite ? `Updated template “${t.spec.name}”.` : `Saved template “${t.spec.name}”.`);
    await reload();
  }

  function planActions(v: PlanView): PlanAction[] {
    const save = async (d: PlanDraft) => {
      const ev = events.find((e) => e.id === d.eventId);
      const start = d.start || (ev ? startForEnd(d.spec, ev.date) : v.plan.start);
      await api.plansSave({ ...v.plan, name: d.spec.name, spec: d.spec, start, event_id: d.eventId });
      editing = null;
      bumpData();
    };
    const out: PlanAction[] = [
      {
        label: "Delete plan",
        danger: true,
        run: async () => {
          await removePlan(v);
          editing = null;
        },
      },
      {
        label: "Save as new template",
        title: "Add these phases to the template library",
        run: async (d) => {
          await save(d);
          await saveAsTemplate(v, false, d.spec.name);
        },
      },
    ];
    if (v.plan.template_id && !v.plan.template_id.startsWith("builtin:")) {
      out.push({
        label: "Overwrite template",
        title: `Replace “${templateName(v.plan.template_id)}” with these phases`,
        run: async (d) => {
          await save(d);
          await saveAsTemplate(v, true);
        },
      });
    }
    out.push({ label: "Save plan", primary: true, run: save });
    return out;
  }

  function templateActions(t: PlanTemplate): PlanAction[] {
    const saveNew = async (d: PlanDraft) => {
      await api.planTemplatesSave({ id: "", builtin: false, derived_from: t.id || null, spec: d.spec });
      editing = null;
      await reload();
    };
    if (t.builtin) return [{ label: "Save as new template", primary: true, run: saveNew }];
    const out: PlanAction[] = [{ label: "Save as new template", run: saveNew }];
    if (t.id) {
      out.unshift({
        label: "Delete",
        danger: true,
        run: async () => {
          if (!(await askConfirm(`Delete template “${t.spec.name}”?`, { action: "Delete", danger: true }))) return;
          await api.planTemplatesDelete(t.id);
          editing = null;
          await reload();
        },
      });
      out.push({
        label: "Save template",
        primary: true,
        run: async (d) => {
          await api.planTemplatesSave({ ...t, spec: d.spec });
          editing = null;
          await reload();
        },
      });
    }
    return out;
  }
</script>

{#if editing?.kind === "plan"}
  {@const v = editing.view}
  <PlanEditor
    title={`Plan: ${v.plan.name}`}
    note={`Made from “${templateName(v.plan.template_id)}”. Changes stay in this plan unless you save them as a template.`}
    spec={v.plan.spec}
    start={v.plan.event_id ? null : v.plan.start}
    eventId={v.plan.event_id ?? null}
    planId={v.plan.id}
    isPlan
    {events}
    {workouts}
    actions={planActions(v)}
    onclose={() => (editing = null)}
  />
{:else if editing?.kind === "template"}
  {@const t = editing.template}
  <PlanEditor
    title={t.builtin ? `${t.spec.name} (built-in)` : t.id ? `Template: ${t.spec.name}` : "New template"}
    note={t.builtin ? "Built-in templates are read-only; save a copy to change it." : null}
    spec={t.spec}
    {events}
    {workouts}
    readonly={t.builtin}
    actions={templateActions(t)}
    onclose={() => (editing = null)}
  />
{:else}
  <div class="manual">
    <section class="plans">
      <div class="row">
        <h3 class="grow">Training plans</h3>
      </div>
      {#if error}<p class="error">{error}</p>{/if}

      <div class="cols">
        <div>
          <h4>In use</h4>
          {#each plans as v (v.plan.id)}
            <div class="plan row">
              <div class="grow">
                <b>{v.plan.name}</b>
                <span class="muted">{v.plan.start} – {v.end} · from {templateName(v.plan.template_id)} · {v.done}/{v.planned} done</span>
              </div>
              {#each LIFTING_APPS as a (a.app)}
                <button
                  onclick={() => exportLifting(v, a.app)}
                  title={`Save the plan's strength sessions from this week on as a file ${a.label} imports`}>{a.label}…</button
                >
              {/each}
              <button onclick={() => (editing = { kind: "plan", view: v })}>Edit</button>
            </div>
          {:else}
            <p class="muted">No plans yet. Make one from a template.</p>
          {/each}

          <h4>New plan</h4>
          <div class="row apply">
            <select bind:value={applyTemplate}>
              {#each templates as t (t.id)}<option value={t.id}>{t.spec.name}{t.builtin ? "" : " (custom)"}</option>{/each}
            </select>
            <input placeholder="Name (optional)" bind:value={applyName} />
            <select bind:value={applyEvent} title="End the plan on an event">
              <option value="">Start on…</option>
              {#each races as e (e.id)}<option value={e.id}>End on {e.date} · {e.name}</option>{/each}
            </select>
            {#if applyEvent === ""}<input type="date" bind:value={applyStart} />{/if}
            <button class="primary" disabled={!applyTemplate} onclick={apply}>Make plan</button>
          </div>
        </div>
        <div>
          <h4>Templates</h4>
          {#each templates as t (t.id)}
            <div class="row template">
              <span class="grow" title={t.spec.description}>{t.spec.name} <span class="muted">{t.builtin ? "built-in" : "custom"}</span></span>
              <button onclick={() => (editing = { kind: "template", template: t })}>{t.builtin ? "View" : "Edit"}</button>
            </div>
          {/each}
          <button onclick={() => (editing = { kind: "template", template: { id: "", builtin: false, derived_from: null, spec: newSpec() } })}>New template</button>
        </div>
      </div>
    </section>

    <PlanForecast note="Under the workouts planned on the calendar. Open a plan or template to see its calendar and how it would change the forecast." />
  </div>
{/if}

<style>
  .manual {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .plans {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 8px;
    background: var(--panel);
  }
  h3 {
    margin: 0;
  }
  h4 {
    margin: 8px 0 4px;
  }
  .cols {
    display: grid;
    grid-template-columns: 2fr 1fr;
    gap: 16px;
  }
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .plan,
  .template {
    border-bottom: 1px solid var(--border);
    padding: 3px 0;
  }
</style>
