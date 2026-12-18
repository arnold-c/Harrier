<script lang="ts">
  // Groups activities done as one session in parts, such as a triathlon's
  // legs and transitions, or edits a group. Activities picked in the list
  // (`ids`) start the group, or join the `existing` one; with none, first
  // pick those that go with the one shown. Then order the parts, and
  // between each two legs type the transition time, use a recorded
  // transition, or skip it.
  import { api, errorMessage } from "../../api/client";
  import type { Activity, ActivityGroup, GroupMember, GroupView, MemberRole } from "../../api/client";
  import { runAction } from "../../app/actions";
  import { askConfirm } from "../../lib/ask";
  import { escapeClose } from "../../lib/escape";
  import { activityDate, activityTime, addDays, duration } from "../../lib/format";
  import { activitySportColour } from "../../lib/sports.svelte";
  import { GROUP_KINDS, gapSeconds, kindTitle, memberName, moveMember, transitionFits } from "../../lib/groups";
  import { byStart } from "../../lib/merge";
  import { parseClock } from "../../lib/workouts";
  import { onMount } from "svelte";
  import { bumpData, pickedActivities, selectedActivity } from "../../state/context";
  import { groups } from "../../state/groups";

  let {
    activity,
    existing,
    ids = [],
    onclose,
  }: { activity: Activity; existing: GroupView | null; ids?: number[]; onclose: () => void } = $props();

  /** Seconds a typed transition starts at when the recordings leave no gap. */
  const DEFAULT_TRANSITION_S = 60;

  // svelte-ignore state_referenced_locally
  let draft = $state<ActivityGroup | null>(existing ? withAdded(existing.group, ids) : null);

  /** The group with the activities appended as legs, to put in place. */
  function withAdded(g: ActivityGroup, add: number[]): ActivityGroup {
    const copy = structuredClone($state.snapshot(g)) as ActivityGroup;
    const legs: GroupMember[] = add.map((id) => ({ role: "leg", label: null, activity_id: id, duration_s: null }));
    return { ...copy, members: [...copy.members, ...legs] };
  }

  onMount(() => {
    if (!existing && ids.length >= 2) void suggest(ids);
  });
  let known = $state<Record<number, Activity>>({});
  let nearby = $state<Activity[]>([]);
  let ticked = $state<Record<number, boolean>>({});
  let error = $state<string | null>(null);
  let busy = $state(false);

  const day = $derived(activityDate(activity.start_utc, activity.tz_offset_s));
  const ownId = $derived(existing?.group.id ?? null);

  // Activities near the day that are in no other group.
  $effect(() => {
    void $groups;
    api
      .listActivities({ from: addDays(day, -1), to: addDays(day, 1), limit: 200 })
      .then((list) => {
        for (const a of list) known[a.id] = a;
        nearby = byStart(
          list.filter((a) => {
            const g = $groups.byMember.get(a.id);
            return !g || g.group.id === ownId;
          }),
        );
        error = null;
      })
      .catch((e) => (error = errorMessage(e)));
  });

  $effect(() => {
    known[activity.id] = activity;
    existing?.parts.forEach((p) => {
      if (p) known[p.id] = p;
    });
  });

  // Parts picked from outside the day around the shown activity.
  $effect(() => {
    for (const id of inDraft) {
      if (known[id]) continue;
      void api
        .getActivity(id)
        .then((d) => (known[id] = d.activity))
        .catch(() => {});
    }
  });

  const inDraft = $derived(new Set(draft?.members.flatMap((m) => (m.activity_id === null ? [] : [m.activity_id])) ?? []));
  const unused = $derived(nearby.filter((a) => !inDraft.has(a.id)));
  const picked = $derived(nearby.filter((a) => a.id !== activity.id && ticked[a.id]));

  async function suggest(chosen: number[]) {
    busy = true;
    try {
      draft = await api.groupsSuggest(chosen);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  const of = (m: GroupMember): Activity | null => (m.activity_id === null ? null : (known[m.activity_id] ?? null));

  function setMembers(members: GroupMember[]) {
    if (draft) draft.members = members;
  }

  function insertAt(i: number, m: GroupMember) {
    if (!draft) return;
    setMembers([...draft.members.slice(0, i), m, ...draft.members.slice(i)]);
  }

  function typeTransition(i: number) {
    if (!draft) return;
    const gap = gapSeconds(of(draft.members[i - 1]), of(draft.members[i]));
    insertAt(i, { role: "transition", label: null, activity_id: null, duration_s: gap ?? DEFAULT_TRANSITION_S });
  }

  function useActivity(i: number, value: string, role: MemberRole) {
    if (!value) return;
    insertAt(i, { role, label: null, activity_id: Number(value), duration_s: null });
  }

  function remove(i: number) {
    if (draft) setMembers(draft.members.filter((_, j) => j !== i));
  }

  function setDuration(m: GroupMember, text: string) {
    const s = parseClock(text);
    if (s !== null && s > 0) m.duration_s = s;
  }

  async function save() {
    if (!draft) return;
    busy = true;
    try {
      const plain = $state.snapshot(draft) as ActivityGroup;
      const view = plain.id === null ? await api.groupsCreate(plain) : await api.groupsUpdate(plain);
      pickedActivities.set([]);
      bumpData();
      if (view.group.combined_id !== null) selectedActivity.set(view.group.combined_id);
      onclose();
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function ungroup() {
    if (!existing?.group.id) return;
    const ok = await askConfirm(`Ungroup “${existing.group.name}”? Its activities stay as they are.`, { action: "Ungroup", danger: true });
    if (!ok) return;
    try {
      await api.groupsDelete(existing.group.id);
      selectedActivity.set(existing.group.members.find((m) => m.activity_id !== null)?.activity_id ?? null);
      bumpData();
      onclose();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function when(a: Activity): string {
    return `${activityTime(a.start_utc, a.tz_offset_s)} · ${duration(a.duration_s)}`;
  }
</script>

<div class="modal-backdrop" use:escapeClose={onclose}>
  <div class="modal form group-dialog" role="dialog" aria-modal="true" aria-label="Group activities">
    {#if !draft}
      <h3>Group “{activity.name}” with…</h3>
      <p class="muted">The other parts of the session, such as a triathlon's other legs and its transitions.</p>
      <ul class="pick">
        {#each nearby.filter((a) => a.id !== activity.id) as a (a.id)}
          <li>
            <label class="row">
              <input type="checkbox" bind:checked={ticked[a.id]} />
              <span class="bar" style:background={activitySportColour(a)}></span>
              <span class="grow">{a.name}</span>
              <span class="muted">{when(a)}</span>
            </label>
          </li>
        {:else}
          <li class="muted">No other activities within a day.</li>
        {/each}
      </ul>
      {#if error}<p class="error">{error}</p>{/if}
      <div class="row">
        <span class="grow"></span>
        <button onclick={onclose}>Cancel</button>
        <button class="primary" disabled={picked.length === 0 || busy} onclick={() => suggest([activity.id, ...picked.map((a) => a.id)])}>Next…</button>
      </div>
    {:else}
      <h3>{draft.id === null ? "New group" : `Edit “${existing?.group.name ?? draft.name}”`}</h3>
      <div class="row">
        <label class="grow">Name <input bind:value={draft.name} /></label>
        <label>
          Kind
          <input list="group-kinds" bind:value={draft.kind} placeholder={kindTitle("triathlon")} />
          <datalist id="group-kinds">{#each GROUP_KINDS as k (k)}<option value={k}></option>{/each}</datalist>
        </label>
      </div>
      <ol class="parts">
        {#each draft.members as m, i (i)}
          {@const a = of(m)}
          {#if i > 0 && transitionFits(draft.members[i - 1], m)}
            <li class="gap row">
              <span class="muted grow">No transition</span>
              <button class="mini" onclick={() => typeTransition(i)} title="Type how long the transition took">Type time</button>
              {#if unused.length}
                <select aria-label="Use a recorded transition" onchange={(e) => useActivity(i, (e.target as HTMLSelectElement).value, "transition")}>
                  <option value="">Use an activity…</option>
                  {#each unused as u (u.id)}<option value={u.id}>{u.name} · {when(u)}</option>{/each}
                </select>
              {/if}
            </li>
          {/if}
          <li class="part row" class:transition={m.role === "transition"}>
            <span class="bar" style:background={a ? activitySportColour(a) : "var(--muted)"}></span>
            <select bind:value={m.role} aria-label="Part">
              <option value="leg">Leg</option>
              <option value="transition">Transition</option>
            </select>
            <input
              class="grow"
              value={m.label ?? ""}
              placeholder={memberName({ ...m, label: null }, a)}
              aria-label="Label"
              oninput={(e) => (m.label = (e.target as HTMLInputElement).value || null)}
            />
            {#if m.activity_id !== null}
              <span class="muted when">{a ? when(a) : `Activity ${m.activity_id}`}</span>
            {:else}
              <input
                class="time"
                value={duration(m.duration_s)}
                aria-label="Time taken"
                title="Time taken, m:ss or h:mm:ss"
                onchange={(e) => setDuration(m, (e.target as HTMLInputElement).value)}
              />
            {/if}
            <button class="mini" disabled={i === 0} onclick={() => setMembers(moveMember(draft!.members, i, -1))} title="Move up">↑</button>
            <button class="mini" disabled={i === draft.members.length - 1} onclick={() => setMembers(moveMember(draft!.members, i, 1))} title="Move down">↓</button>
            <button class="mini danger" onclick={() => remove(i)} title={m.role === "transition" ? "Skip this transition" : "Take out of the group"}>✕</button>
          </li>
        {/each}
      </ol>
      <div class="row">
        {#if unused.length}
          <select aria-label="Add a part" onchange={(e) => { const s = e.target as HTMLSelectElement; useActivity(draft!.members.length, s.value, "leg"); s.value = ""; }}>
            <option value="">Add an activity…</option>
            {#each unused as u (u.id)}<option value={u.id}>{u.name} · {when(u)}</option>{/each}
          </select>
        {/if}
        <button class="mini" onclick={() => runAction("import-files")} title="Import a transition or leg recorded in its own file; it then shows here">Import a file…</button>
        <span class="grow"></span>
      </div>
      <label>Notes <textarea rows="2" bind:value={draft.notes_md}></textarea></label>
      {#if error}<p class="error">{error}</p>{/if}
      <div class="row">
        {#if existing?.group.id}<button class="danger" onclick={ungroup}>Ungroup</button>{/if}
        <span class="grow"></span>
        <button onclick={onclose}>Cancel</button>
        <button class="primary" disabled={busy || !draft.name.trim()} onclick={save}>Save</button>
      </div>
    {/if}
  </div>
</div>

<style>
  h3 {
    margin: 0 0 8px;
  }
  .group-dialog {
    min-width: min(640px, 92vw);
  }
  ul.pick,
  ol.parts {
    list-style: none;
    margin: 8px 0;
    padding: 0;
    max-height: 50vh;
    overflow: auto;
  }
  li {
    padding: 3px 0;
    gap: 6px;
  }
  li.transition {
    padding-left: 18px;
  }
  li.gap {
    padding-left: 18px;
    font-size: 0.9em;
  }
  .bar {
    width: 4px;
    align-self: stretch;
    min-height: 1.2em;
    border-radius: 2px;
  }
  .time {
    width: 6em;
  }
  .when {
    white-space: nowrap;
  }
</style>
