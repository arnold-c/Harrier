<script lang="ts">
  // The manual planner: plans in use with their progress, making a plan
  // from a template (from a start date or ending on an event), the template
  // library, and the capacity forecast under the calendar. A plan or
  // template opens in its editor in place of the lists. Any template can be
  // edited and saved as a named copy, or over itself; saving over a
  // built-in keeps the original, which comes back when the saved one is
  // reset. A plan keeps its own copy of its template and saves back only as
  // a new template, or over its own when asked. A plan's strength sessions
  // export to openGym or Liftosaur from this week on.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Event, ImportSchedule, LibraryWorkout, LiftingApp, PlanImport, PlanTemplate, PlanView } from "../../api/bindings";
  import { askConfirm, askText, notify, tell } from "../../lib/ask";
  import { pickFile, saveFile } from "../../lib/dialog";
  import {
    LIFTING_APPS,
    copyName,
    findTemplate,
    liftingFileName,
    liftingSummary,
    newSpec,
    startForEnd,
    templateKind,
    today,
    type PlanAction,
    type PlanDraft,
  } from "../../lib/plans";
  import { bumpData, dataVersion } from "../../state/context";
  import PlanForecast from "../plan/PlanForecast.svelte";
  import PlanEditor from "./PlanEditor.svelte";

  let plans = $state<PlanView[]>([]);
  let templates = $state<PlanTemplate[]>([]);
  /** Ids of the built-in templates deleted from the list. */
  let hiddenBuiltins = $state<string[]>([]);
  let workouts = $state<LibraryWorkout[]>([]);
  let events = $state<Event[]>([]);
  let error = $state<string | null>(null);

  let applyTemplate = $state("");
  let applyName = $state("");
  let applyStart = $state(today());
  let applyEvent = $state<number | "">("");

  type Editing =
    | { kind: "plan"; view: PlanView }
    | { kind: "template"; template: PlanTemplate }
    | { kind: "import"; result: PlanImport; path: string };
  let editing = $state<Editing | null>(null);

  async function reload() {
    if (!inTauri()) return;
    try {
      [plans, templates, workouts, events, hiddenBuiltins] = await Promise.all([
        api.plansList(),
        api.planTemplatesList(),
        api.workoutsList(),
        api.eventsList(today(), null),
        api.planTemplatesHidden(),
      ]);
      if (!templates.some((t) => t.id === applyTemplate)) applyTemplate = templates[0]?.id ?? "";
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
  const templateName = (id: string | null | undefined) => findTemplate(templates, id)?.spec.name ?? id ?? "none";

  /** Asks for a new template's name; null when cancelled. */
  const askName = (original: string, d: PlanDraft) => askText("Name of the new template", copyName(original, d.spec.name));

  /** Saves a named copy of `t` and opens it, so it can be edited without touching `t`. */
  async function duplicate(t: PlanTemplate) {
    const name = await askText("Name of the copy", copyName(t.spec.name, t.spec.name));
    if (!name) return;
    try {
      const copy = await api.planTemplatesSave({ id: "", builtin: false, derived_from: t.id, spec: { ...t.spec, name } });
      await reload();
      editing = { kind: "template", template: copy };
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const SCHEDULE_LABELS: Record<ImportSchedule, string> = {
    weekly: "Weekly schedule",
    rotation: "Rotation of days",
  };

  /**
   * Imports an openGym backup or plan file (asking for it when no path is
   * given) as a template to review, laid out by `schedule` or as openGym
   * runs it.
   */
  async function importOpengym(path?: string, schedule: ImportSchedule | null = null) {
    try {
      const file = path ?? (await pickFile("openGym backup or plan file", ["json"]));
      if (!file) return;
      const result = await api.planTemplatesImportOpengym(file, schedule);
      await reload();
      editing = { kind: "import", result, path: file };
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function restoreBuiltins() {
    try {
      await api.planTemplatesRestoreBuiltins();
      await reload();
    } catch (e) {
      error = errorMessage(e);
    }
  }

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

  /**
   * Takes a plan off the calendar: its workouts still to do go, and the
   * plan leaves the plans in use. Done, past and edited days stay, and the
   * template it came from is untouched. True when it was removed.
   */
  async function removePlan(v: PlanView): Promise<boolean> {
    const ask = `Remove “${v.plan.name}” from the calendar? Its workouts still to do are taken off; done, past and edited days stay, and its template is kept.`;
    if (!(await askConfirm(ask, { action: "Remove", danger: true }))) return false;
    try {
      await api.plansDelete(v.plan.id!);
      bumpData();
      return true;
    } catch (e) {
      error = errorMessage(e);
      return false;
    }
  }

  /** Writes the plan's strength sessions from this week on as a file `app` imports. */
  async function exportLifting(v: PlanView, app: LiftingApp) {
    try {
      const label = LIFTING_APPS.find((a) => a.app === app)?.label ?? app;
      const target = await saveFile(`${label} plan`, ["json"], liftingFileName(v.plan.name, app));
      if (!target) return;
      const r = await api.planExportLifting(v.plan.id!, app, today(), target.path);
      await target.finish();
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
        label: "Remove from calendar",
        title: "Take this plan's workouts still to do off the calendar; its template is kept",
        danger: true,
        run: async () => {
          if (await removePlan(v)) editing = null;
        },
      },
      {
        label: "Save as new template…",
        title: "Save the plan, and add its phases to the template library under a name",
        run: async (d) => {
          const name = await askName(templateName(v.plan.template_id), d);
          if (!name) return;
          await save(d);
          await saveAsTemplate(v, false, name);
        },
      },
    ];
    if (v.plan.template_id) {
      const builtin = v.plan.template_id.startsWith("builtin:") && !findTemplate(templates, v.plan.template_id)?.replaces;
      out.push({
        label: "Overwrite template",
        title: builtin
          ? `Save the plan, and save its phases over the built-in “${templateName(v.plan.template_id)}” (the original can be brought back)`
          : `Save the plan, and replace “${templateName(v.plan.template_id)}” with its phases`,
        run: async (d) => {
          await save(d);
          await saveAsTemplate(v, true);
        },
      });
    }
    out.push({ label: "Save plan", primary: true, run: save });
    return out;
  }

  /** Saves a template's draft and goes back to the lists. */
  async function saved(f: () => Promise<PlanTemplate>) {
    const t = await f();
    notify(`Saved template “${t.spec.name}”.`);
    editing = null;
    await reload();
  }

  function templateActions(t: PlanTemplate): PlanAction[] {
    const kind = templateKind(t);
    if (!t.id) {
      const save = (d: PlanDraft) => saved(() => api.planTemplatesSave({ ...t, spec: d.spec }));
      return [{ label: "Save template", primary: true, run: save }];
    }
    /** Deletes template `id` after asking `ask`. */
    const remove = (label: string, ask: string, action: string, id: string, title?: string): PlanAction => ({
      label,
      title,
      danger: true,
      run: async () => {
        if (!(await askConfirm(ask, { action, danger: true }))) return;
        await api.planTemplatesDelete(id);
        editing = null;
        await reload();
      },
    });
    const restorable = "Deleted built-in templates can be restored from the template list; plans made from it keep their copy.";
    const out: PlanAction[] = [
      kind === "custom"
        ? remove("Delete", `Delete template “${t.spec.name}”? Plans made from it keep their copy.`, "Delete", t.id)
        : remove(
            "Delete",
            `Delete the built-in template “${t.spec.name}”${kind === "edited built-in" ? " and your changes to it" : ""}? ${restorable}`,
            "Delete",
            t.replaces ?? t.id,
          ),
    ];
    if (kind === "edited built-in") {
      out.push(
        remove(
          "Reset to built-in",
          `Drop your changes to “${t.spec.name}” and bring back the built-in?`,
          "Reset",
          t.id,
          "Drop your changes and bring the built-in template back",
        ),
      );
    }
    out.push({
      label: "Save as new template…",
      title: "Add a copy under a name; this template stays as it was",
      run: async (d) => {
        const name = await askName(t.spec.name, d);
        if (!name) return;
        await saved(() => api.planTemplatesSave({ id: "", builtin: false, derived_from: t.id, spec: { ...d.spec, name } }));
      },
    });
    out.push(
      kind === "built-in"
        ? {
            label: "Save over built-in",
            title: "Use these phases in place of the built-in template; it can be brought back with Reset",
            primary: true,
            run: (d) => saved(() => api.planTemplatesReplaceBuiltin(t.id, d.spec)),
          }
        : {
            label: "Save template",
            title: "Save over this template",
            primary: true,
            run: (d) => saved(() => api.planTemplatesSave({ ...t, spec: d.spec })),
          },
    );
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
{:else if editing?.kind === "import"}
  {@const imp = editing}
  {#key imp.result}
    <PlanEditor
      title={`Imported from openGym: ${imp.result.template.spec.name}`}
      note={`${imp.result.workouts} routine${imp.result.workouts === 1 ? "" : "s"} saved to your workout library. Review the plan, then save it as a template.`}
      spec={imp.result.template.spec}
      {events}
      {workouts}
      actions={[{ label: "Save template", primary: true, run: (d) => saved(() => api.planTemplatesSave({ ...imp.result.template, spec: d.spec })) }]}
      onclose={() => (editing = null)}
    >
      {#snippet header()}
        {#if imp.result.schedules.length > 1}
          <label class="row">
            Lay out by
            <select value={imp.result.schedule} onchange={(e) => importOpengym(imp.path, (e.target as HTMLSelectElement).value as ImportSchedule)}>
              {#each imp.result.schedules as s, i (s)}
                <option value={s}>{SCHEDULE_LABELS[s]}{i === 0 ? " (as openGym runs it)" : ""}</option>
              {/each}
            </select>
          </label>
        {/if}
        {#each imp.result.notes as n (n)}<p class="muted">{n}</p>{/each}
      {/snippet}
    </PlanEditor>
  {/key}
{:else if editing?.kind === "template"}
  {@const t = editing.template}
  <PlanEditor
    title={t.id ? `Template: ${t.spec.name}` : "New template"}
    note={templateKind(t) === "built-in"
      ? "A built-in template. Save your changes as a named copy, or over the built-in; the original can be brought back."
      : templateKind(t) === "edited built-in"
        ? "Your version of a built-in template. Reset brings the original back."
        : null}
    spec={t.spec}
    {events}
    {workouts}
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
              <button
                class="danger"
                title="Take this plan's workouts still to do off the calendar; its template is kept"
                onclick={() => removePlan(v)}>Remove from calendar</button
              >
            </div>
          {:else}
            <p class="muted">No plans yet. Add a template to the calendar below.</p>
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
            {#if applyEvent === ""}<input type="date" bind:value={applyStart} title="The plan's first day, on any day of the week; its weeks run from that weekday" />{/if}
            <button class="primary" disabled={!applyTemplate} onclick={apply} title="Lay the template's workouts out on the calendar as a plan">Add to calendar</button>
          </div>
        </div>
        <div>
          <h4>Templates</h4>
          {#each templates as t (t.id)}
            <div class="row template">
              <span class="grow" title={t.spec.description}>{t.spec.name} <span class="muted">{templateKind(t)}</span></span>
              <button onclick={() => duplicate(t)} title="Save a named copy and open it, leaving this template as it is">Duplicate</button>
              <button onclick={() => (editing = { kind: "template", template: t })}>Edit</button>
            </div>
          {/each}
          {#if hiddenBuiltins.length}
            <button onclick={restoreBuiltins} title="List the built-in templates you deleted again">
              Restore {hiddenBuiltins.length} deleted built-in template{hiddenBuiltins.length === 1 ? "" : "s"}
            </button>
          {/if}
          <button onclick={() => (editing = { kind: "template", template: { id: "", builtin: false, derived_from: null, spec: newSpec() } })}>New template</button>
          <button onclick={() => importOpengym()} title="Make a template from the routines and schedule in an openGym backup or shared plan file">Import from openGym…</button>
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
