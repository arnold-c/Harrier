import { describe, expect, it } from "vitest";
import type { Activity, GroupMember, GroupView } from "../src/api/bindings";
import {
  foldGroups,
  gapSeconds,
  groupIndex,
  groupOf,
  memberName,
  moveMember,
  pickAfterClick,
  planGrouping,
  transitionFits,
  visibleIds,
} from "../src/lib/groups";

const act = (id: number, start: string, duration_s = 600, name = `A${id}`): Activity =>
  ({ id, name, start_utc: start, tz_offset_s: 0, duration_s, sport: "run", sub_sport: null }) as Activity;

const leg = (id: number): GroupMember => ({ role: "leg", label: null, activity_id: id, duration_s: null });
const t1: GroupMember = { role: "transition", label: null, activity_id: null, duration_s: 95 };

const tri: GroupView = {
  group: { id: 1, name: "Sprint", kind: "triathlon", notes_md: "", members: [leg(2), t1, leg(3)], combined_id: 50 },
  combined: act(50, "2025-06-01T07:00:00Z", 3000),
  parts: [act(2, "2025-06-01T07:00:00Z"), null, act(3, "2025-06-01T07:12:00Z")],
};

describe("activity groups", () => {
  it("folds a group's parts into one row where its first part was", () => {
    const index = groupIndex([tri]);
    // The list is newest first: the run leg, then the swim, then another day.
    const list = [act(9, "2025-06-02T07:00:00Z"), act(3, "2025-06-01T07:12:00Z"), act(2, "2025-06-01T07:00:00Z"), act(1, "2025-05-30T07:00:00Z")];
    const rows = foldGroups(list, index);
    expect(rows.map((r) => (r.kind === "activity" ? r.activity.id : `g${r.view.group.id}`))).toEqual([9, "g1", 1]);

    // Closed, the keyboard steps over the group as one row; open, through its parts.
    expect(visibleIds(rows, null)).toEqual([9, 50, 1]);
    expect(visibleIds(rows, groupOf(index, 3))).toEqual([9, 50, 2, 3, 1]);
    expect(groupOf(index, 50)?.group.id).toBe(1);
    expect(groupOf(index, 9)).toBeNull();
  });

  it("leaves a group unbuilt yet as its activities", () => {
    const unbuilt = { ...tri, group: { ...tri.group, combined_id: null } };
    const rows = foldGroups([act(2, "2025-06-01T07:00:00Z")], groupIndex([unbuilt]));
    expect(rows).toEqual([{ kind: "activity", activity: act(2, "2025-06-01T07:00:00Z") }]);
  });

  it("names parts and finds room and time for transitions", () => {
    expect(memberName(t1, null)).toBe("Transition");
    expect(memberName({ ...leg(2), label: "Prone 1" }, act(2, "2025-06-01T07:00:00Z"))).toBe("Prone 1");
    expect(memberName(leg(2), act(2, "2025-06-01T07:00:00Z", 600, "Swim"))).toBe("Swim");
    expect(transitionFits(leg(2), leg(3))).toBe(true);
    expect(transitionFits(leg(2), t1)).toBe(false);
    // The swim ends at 07:10; the bike starts at 07:12.
    expect(gapSeconds(act(2, "2025-06-01T07:00:00Z"), act(3, "2025-06-01T07:12:00Z"))).toBe(120);
    expect(gapSeconds(act(2, "2025-06-01T07:00:00Z"), act(3, "2025-06-01T07:05:00Z"))).toBeNull();
    expect(moveMember([1, 2, 3], 0, 1)).toEqual([2, 1, 3]);
    expect(moveMember([1, 2, 3], 0, -1)).toEqual([1, 2, 3]);
  });

  it("picks rows with Cmd- and Shift-click", () => {
    const rows = [9, 50, 2, 3, 1];
    const click = (picked: number[], id: number, o: Partial<Parameters<typeof pickAfterClick>[3]>) =>
      pickAfterClick(picked, rows, id, { toggle: false, range: false, anchor: null, selected: 9, ...o });
    // Cmd-click adds to the shown activity, and takes off again.
    expect(click([], 2, { toggle: true })).toEqual([9, 2]);
    expect(click([9, 2], 3, { toggle: true })).toEqual([9, 2, 3]);
    expect(click([9, 2, 3], 9, { toggle: true })).toEqual([2, 3]);
    // Shift-click picks the run from the last click, either way.
    expect(click([], 3, { range: true, anchor: 50 })).toEqual([50, 2, 3]);
    expect(click([], 9, { range: true, anchor: 2 })).toEqual([9, 50, 2]);
    // A plain click picks nothing beyond the selection.
    expect(click([9, 2], 1, {})).toEqual([]);
  });

  it("plans a new group, or adding to the one group the picks touch", () => {
    const index = groupIndex([tri]);
    expect(planGrouping([7, 8], index)).toEqual({ existing: null, add: [7, 8] });
    expect(planGrouping([50, 7], index)).toEqual({ existing: tri, add: [7] });
    expect(planGrouping([2, 3], index)).toEqual({ existing: tri, add: [] });
    const other = { ...tri, group: { ...tri.group, id: 2, members: [leg(8)], combined_id: 60 } };
    expect(planGrouping([2, 8], groupIndex([tri, other]))).toHaveProperty("error");
  });
});
