import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/api/client";
import type { Activity, ActivityGroup, GroupView } from "../src/api/bindings";
import GroupDialog from "../src/views/groups/GroupDialog.svelte";

const act = (id: number, start: string, duration_s: number, sport: Activity["sport"]): Activity =>
  ({ id, name: `${sport} ${id}`, start_utc: start, tz_offset_s: 0, duration_s, sport, sub_sport: null }) as Activity;

const bike = act(1, "2025-06-01T07:00:00Z", 3600, "bike");
const run = act(2, "2025-06-01T08:06:40Z", 1200, "run");

const brick: GroupView = {
  group: {
    id: 5,
    name: "Brick",
    kind: "brick",
    notes_md: "",
    members: [
      { role: "leg", label: null, activity_id: 1, duration_s: null },
      { role: "leg", label: null, activity_id: 2, duration_s: null },
    ],
    combined_id: 9,
  },
  combined: act(9, "2025-06-01T07:00:00Z", 5200, "other"),
  parts: [bike, run],
};

describe("the group dialog", () => {
  let component: ReturnType<typeof mount> | null = null;
  afterEach(() => {
    if (component) void unmount(component);
    component = null;
    document.body.innerHTML = "";
    vi.restoreAllMocks();
  });

  it("times a transition from the pause between two legs, or skips it", async () => {
    vi.spyOn(api, "listActivities").mockResolvedValue([bike, run]);
    const update = vi.spyOn(api, "groupsUpdate").mockImplementation(async (g: ActivityGroup) => ({ ...brick, group: g }));
    component = mount(GroupDialog, { target: document.body, props: { activity: bike, existing: brick, onclose: () => {} } });
    await tick();

    const button = (text: string) => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === text)!;
    expect(document.body.textContent).toContain("No transition");
    button("Type time").click();
    await tick();
    const time = document.querySelector<HTMLInputElement>('input[aria-label="Time taken"]')!;
    // The bike ends at 08:00; the run starts at 08:06:40.
    expect(time.value).toBe("6:40");
    time.value = "2:05";
    time.dispatchEvent(new Event("change", { bubbles: true }));
    button("Save").click();

    await vi.waitFor(() => expect(update).toHaveBeenCalled());
    expect(update.mock.calls[0][0].members).toEqual([
      { role: "leg", label: null, activity_id: 1, duration_s: null },
      { role: "transition", label: null, activity_id: null, duration_s: 125 },
      { role: "leg", label: null, activity_id: 2, duration_s: null },
    ]);
  });

  it("starts from the activities picked in the list", async () => {
    vi.spyOn(api, "listActivities").mockResolvedValue([bike, run]);
    const suggest = vi.spyOn(api, "groupsSuggest").mockResolvedValue({ ...brick.group, id: null, combined_id: null });
    component = mount(GroupDialog, { target: document.body, props: { activity: bike, existing: null, ids: [2, 1], onclose: () => {} } });
    await vi.waitFor(() => expect(document.body.textContent).toContain("New group"));
    expect(suggest).toHaveBeenCalledWith([2, 1]);
  });

  it("adds picked activities to a group as legs", async () => {
    const extra = act(3, "2025-06-01T08:30:00Z", 600, "swim");
    vi.spyOn(api, "listActivities").mockResolvedValue([bike, run, extra]);
    component = mount(GroupDialog, { target: document.body, props: { activity: bike, existing: brick, ids: [3], onclose: () => {} } });
    const labels = () => [...document.querySelectorAll<HTMLInputElement>('input[aria-label="Label"]')].map((i) => i.placeholder);
    await vi.waitFor(() => expect(labels()).toEqual(["bike 1", "run 2", "swim 3"]));
  });
});
