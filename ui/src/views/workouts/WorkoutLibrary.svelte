<script lang="ts">
  // The workout library as a sidebar: search and sport filter, workouts
  // grouped by sport. Workouts drag onto calendar days. Opening a built-in
  // shows it read-only with Duplicate; opening a custom workout edits it.
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { LibraryWorkout, Sport } from "../../api/bindings";
  import { askConfirm, askText } from "../../lib/ask";
  import { SPORT_COLOURS, SPORT_LABELS, isoDate } from "../../lib/format";
  import { filterWorkouts, groupBySport, newWorkout, type EditorAction } from "../../lib/workouts";
  import { dataVersion } from "../../state/context";
  import { draggable } from "../../lib/drag";
  import WorkoutEditor from "./WorkoutEditor.svelte";

  let { onclose }: { onclose?: () => void } = $props();

  let all = $state<LibraryWorkout[]>([]);
  let search = $state("");
  let sport = $state<Sport | "">("");
  let error = $state<string | null>(null);
  let editing = $state<LibraryWorkout | null>(null);
  let newSport = $state<Sport>("bike");

  async function reload() {
    if (!inTauri()) return;
    try {
      all = await api.workoutsList();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    reload();
  });

  const groups = $derived(groupBySport(filterWorkouts(all, search, sport || null)));

  async function duplicate(w: LibraryWorkout) {
    try {
      const copy = await api.workoutsDuplicate(w.id);
      await reload();
      editing = copy;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function remove(w: LibraryWorkout) {
    if (!(await askConfirm(`Delete “${w.workout.name}” from the library?`, { action: "Delete", danger: true }))) return;
    try {
      await api.workoutsDelete(w.id);
      editing = null;
      await reload();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function makeVariant(w: LibraryWorkout) {
    const label = await askText("Variant label (Indoor, Outdoor, Treadmill…)", "Indoor");
    if (!label) return;
    try {
      const v = await api.workoutsMakeVariant(w.id, label);
      await reload();
      editing = v;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function actionsFor(w: LibraryWorkout): EditorAction[] {
    const variant: EditorAction = { label: "Make variant…", title: "A version of this workout for indoors, a treadmill, another pool…", run: () => makeVariant(w) };
    if (w.builtin) return [variant, { label: "Duplicate to edit", primary: true, run: () => duplicate(w) }];
    const save = async (draft: LibraryWorkout) => {
      editing = await api.workoutsSave(draft);
      await reload();
    };
    const out: EditorAction[] = [
      {
        label: "Save as new workout",
        run: async (draft) => {
          editing = await api.workoutsSave({ ...draft, id: "", derived_from: w.id || draft.derived_from });
          await reload();
        },
      },
      { label: "Save", primary: true, run: save },
    ];
    if (w.id) out.unshift({ label: "Delete", danger: true, run: () => remove(w) }, variant);
    return out;
  }
</script>

<aside class="library">
  <div class="row">
    <h3 class="grow">Workouts</h3>
    {#if onclose}<button title="Hide the library" onclick={onclose}>✕</button>{/if}
  </div>
  <input type="search" placeholder="Search workouts" bind:value={search} />
  <div class="row">
    <select bind:value={sport}>
      <option value="">All sports</option>
      {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
    </select>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <div class="list">
    {#each groups as [s, ws] (s)}
      <h4 style:color={SPORT_COLOURS[s]}>{SPORT_LABELS[s]}</h4>
      {#each ws as w (w.id)}
        <button
          class="item"
          class:variant={w.variant_of != null}
          style:border-left-color={SPORT_COLOURS[s]}
          use:draggable={{ kind: "workout", id: w.id, label: w.workout.name }}
          onclick={() => (editing = w)}
          title={`${w.workout.description ? `${w.workout.description}\n` : ""}Drag onto a calendar day to plan it.`}
        >
          <span class="name">{w.workout.name}</span>
          <span class="meta muted">
            {#if w.variant}{w.variant} variant · {/if}{#if w.builtin}built-in{:else}v{w.version}{/if}
            {#if w.tags?.length}· {w.tags.join(", ")}{/if}
          </span>
        </button>
      {/each}
    {:else}
      <p class="muted">No workouts match.</p>
    {/each}
  </div>
  <div class="row new">
    <select bind:value={newSport}>
      {#each Object.entries(SPORT_LABELS) as [k, l] (k)}<option value={k}>{l}</option>{/each}
    </select>
    <button onclick={() => (editing = newWorkout(newSport))}>New workout</button>
  </div>
</aside>

{#if editing}
  {@const w = editing}
  {#key `${w.id}@${w.version}`}
  <WorkoutEditor
    title={w.builtin ? `${w.workout.name} (built-in)` : w.id ? `Edit ${w.workout.name}` : "New workout"}
    note={w.builtin ? "Built-in workouts are read-only. Duplicate one to make your own version." : null}
    initial={w}
    date={isoDate(new Date())}
    readonly={w.builtin}
    actions={actionsFor(w)}
    onclose={() => (editing = null)}
  />
  {/key}
{/if}

<style>
  .library {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 260px;
    min-width: 220px;
    padding: 6px;
    background: var(--panel-2);
    border-left: 1px solid var(--border);
    overflow: hidden;
  }
  h3 {
    margin: 0;
  }
  h4 {
    margin: 8px 0 2px;
    font-size: calc(12px * var(--font-scale, 1));
    text-transform: uppercase;
  }
  .list {
    flex: 1;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .item {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    text-align: left;
    border: 1px solid var(--border);
    border-left: 4px solid var(--accent);
    border-radius: 4px;
    background: var(--panel);
    padding: 3px 6px;
  }
  .name {
    font-weight: 600;
  }
  .item.variant {
    margin-left: 14px;
  }
  .meta {
    font-size: calc(11px * var(--font-scale, 1));
  }
</style>
