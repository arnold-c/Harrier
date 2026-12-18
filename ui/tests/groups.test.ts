import { describe, expect, it } from "vitest";
import type { Activity, GroupMember, GroupView } from "../src/api/bindings";
import { foldGroups, gapSeconds, groupIndex, groupOf, memberName, moveMember, transitionFits, visibleIds } from "../src/lib/groups";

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
});
