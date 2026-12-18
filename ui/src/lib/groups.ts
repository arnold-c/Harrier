// Activity groups: activities done as one session in parts, such as a
// triathlon's legs and transitions. Helpers for folding them in the
// activity list and editing them.

import type { Activity, ActivityGroup, GroupMember, GroupView } from "../api/bindings";

/** Kinds offered when naming a group; any other text works too. */
export const GROUP_KINDS = ["triathlon", "duathlon", "aquathlon", "biathlon", "swimrun", "brick", "multisport"];

/** The sub-sport of an activity that is a transition between legs. */
export const TRANSITION = "transition";

/** Groups by the activities they hold and by their combined activity. */
export type GroupIndex = {
  byMember: Map<number, GroupView>;
  byCombined: Map<number, GroupView>;
};

export function groupIndex(views: GroupView[]): GroupIndex {
  const byMember = new Map<number, GroupView>();
  const byCombined = new Map<number, GroupView>();
  for (const v of views) {
    if (v.group.combined_id !== null) byCombined.set(v.group.combined_id, v);
    for (const m of v.group.members) if (m.activity_id !== null) byMember.set(m.activity_id, v);
  }
  return { byMember, byCombined };
}

/** The group an activity is part of, or whose combined activity it is. */
export function groupOf(index: GroupIndex, id: number | null): GroupView | null {
  if (id === null) return null;
  return index.byCombined.get(id) ?? index.byMember.get(id) ?? null;
}

/** A row of the activity list: an activity, or a group folded in its place. */
export type ListRow = { kind: "activity"; activity: Activity } | { kind: "group"; view: GroupView };

/**
 * The list with each built group shown once, where its first listed part
 * would be, in place of its parts.
 */
export function foldGroups(activities: Activity[], index: GroupIndex): ListRow[] {
  const shown = new Set<number>();
  const rows: ListRow[] = [];
  for (const a of activities) {
    const view = index.byMember.get(a.id);
    const gid = view?.group.id ?? null;
    if (!view || gid === null || view.group.combined_id === null) {
      rows.push({ kind: "activity", activity: a });
    } else if (!shown.has(gid)) {
      shown.add(gid);
      rows.push({ kind: "group", view });
    }
  }
  return rows;
}

/** Ids a keyboard steps through: activities, groups and the open group's parts. */
export function visibleIds(rows: ListRow[], open: GroupView | null): number[] {
  return rows.flatMap((r) => {
    if (r.kind === "activity") return [r.activity.id];
    const own = r.view.group.combined_id === null ? [] : [r.view.group.combined_id];
    const parts = r.view === open || r.view.group.id === open?.group.id ? recordedIds(r.view.group) : [];
    return [...own, ...parts];
  });
}

function recordedIds(g: ActivityGroup): number[] {
  return g.members.flatMap((m) => (m.activity_id === null ? [] : [m.activity_id]));
}

/** A part's name: its label, else its activity's name, else its role. */
export function memberName(m: GroupMember, a: Activity | null): string {
  return m.label?.trim() || a?.name || (m.role === "transition" ? "Transition" : "Leg");
}

/** A part's length in seconds. */
export function memberSeconds(m: GroupMember, a: Activity | null): number {
  return a?.duration_s ?? m.duration_s ?? 0;
}

/** A group's kind as a title: "triathlon" → "Triathlon". */
export function kindTitle(kind: string): string {
  return kind ? kind[0].toUpperCase() + kind.slice(1) : "Group";
}

/** Whether two parts next to each other are both legs, so a transition could go between. */
export function transitionFits(before: GroupMember | undefined, after: GroupMember | undefined): boolean {
  return before?.role === "leg" && after?.role === "leg";
}

/** Seconds between the end of one recording and the start of the next, if both are known and it is positive. */
export function gapSeconds(before: Activity | null, after: Activity | null): number | null {
  if (!before || !after) return null;
  const end = Date.parse(before.start_utc) / 1000 + before.duration_s;
  const gap = Math.round(Date.parse(after.start_utc) / 1000 - end);
  return gap > 0 ? gap : null;
}

/**
 * The ids picked after a click: Cmd/Ctrl toggles one (starting from the
 * selected activity), Shift picks the run of rows from the anchor, a plain
 * click picks none beyond the selection.
 */
export function pickAfterClick(
  picked: number[],
  rows: number[],
  id: number,
  opts: { toggle: boolean; range: boolean; anchor: number | null; selected: number | null },
): number[] {
  if (opts.range) {
    const from = rows.indexOf(opts.anchor ?? opts.selected ?? id);
    const to = rows.indexOf(id);
    if (from < 0 || to < 0) return [id];
    return rows.slice(Math.min(from, to), Math.max(from, to) + 1);
  }
  if (opts.toggle) {
    const base = picked.length > 0 ? picked : opts.selected !== null ? [opts.selected] : [];
    return base.includes(id) ? base.filter((x) => x !== id) : [...base, id];
  }
  return [];
}

/** What grouping picked activities does: start a group, or add to the one group they touch. */
export type GroupingPlan = { existing: GroupView | null; add: number[] } | { error: string };

/**
 * Plans grouping `ids` (a group's combined activity stands for its group):
 * the group they touch, if one, and the activities to add to it.
 */
export function planGrouping(ids: number[], index: GroupIndex): GroupingPlan {
  const touched = new Map<number, GroupView>();
  const add: number[] = [];
  for (const id of ids) {
    const g = index.byCombined.get(id) ?? index.byMember.get(id);
    if (g && g.group.id !== null) touched.set(g.group.id, g);
    else if (!add.includes(id)) add.push(id);
  }
  if (touched.size > 1) return { error: "These activities are in different groups. Ungroup one first." };
  return { existing: [...touched.values()][0] ?? null, add };
}

/** The members with a part moved one place up (-1) or down (1). */
export function moveMember<T>(list: T[], i: number, by: -1 | 1): T[] {
  const j = i + by;
  if (j < 0 || j >= list.length) return list;
  const next = [...list];
  [next[i], next[j]] = [next[j], next[i]];
  return next;
}
