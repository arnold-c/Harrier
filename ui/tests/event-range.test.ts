import { mount, tick, unmount } from "svelte";
import { get } from "svelte/store";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { api } from "../src/api/client";
import type { Activity, Event as CalendarEvent, Season } from "../src/api/bindings";
import { FALLBACK_OVERVIEW_DEFAULT, customRanges, defaultOverviewRange, rangeChoice, resetUserPickedRange, rolling } from "../src/state/context";
import { groupViews } from "../src/state/groups";
import SeasonPane from "../src/views/overview/SeasonPane.svelte";

describe("adding an event on the Overview", () => {
  let host: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;
  let events: CalendarEvent[] = [];

  beforeEach(() => {
    host = document.createElement("div");
    document.body.appendChild(host);
    defaultOverviewRange.set(FALLBACK_OVERVIEW_DEFAULT);
    customRanges.set([]);
    resetUserPickedRange();
    localStorage.clear();
    rangeChoice.set(rolling("6w"));
    events = [];
    const season: Season = {
      id: 1,
      name: "2024",
      kind: "season",
      start_date: "2024-01-01",
      end_date: "2024-12-31",
      parent_id: null,
      colour: "#4e79a7",
      sort_order: 10,
    };
    vi.spyOn(api, "seasonsList").mockResolvedValue([season]);
    vi.spyOn(api, "groupsList").mockImplementation(async () => get(groupViews));
    vi.spyOn(api, "eventsList").mockImplementation(async () => events.map((e) => ({ ...e })));
    vi.spyOn(api, "eventsUpsert").mockImplementation(async (e) => {
      const saved = { ...e, id: events.length + 1 };
      events.push(saved);
      return saved;
    });
  });

  afterEach(() => {
    if (component) void unmount(component);
    component = null;
    host.remove();
    vi.restoreAllMocks();
    delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
    resetUserPickedRange();
    localStorage.clear();
  });

  const field = (name: string) => [...document.querySelectorAll("label")].find((l) => l.textContent?.startsWith(name))!;

  async function openNewEvent(name: string) {
    const eventsHead = [...host.querySelectorAll("h4")].find((h) => h.textContent === "Events")!;
    eventsHead.parentElement!.querySelector("button")!.click();
    await tick();
    const input = field("Name").querySelector("input")!;
    input.value = name;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    await tick();
  }

  const save = () => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent === "Save")!.click();

  it("keeps the chosen season's range", async () => {
    component = mount(SeasonPane, { target: host, props: { onfitcp: () => {} } });
    await vi.waitFor(() => expect(host.querySelector('li[data-season-id="1"]')).not.toBeNull());
    host.querySelector<HTMLLIElement>('li[data-season-id="1"]')!.click();
    await tick();
    expect(get(rangeChoice).range).toEqual({ from: "2024-01-01", to: "2024-12-31" });

    await openNewEvent("Race");
    save();
    await vi.waitFor(() => expect(host.textContent).toContain("Race"));
    expect(get(rangeChoice).range).toEqual({ from: "2024-01-01", to: "2024-12-31" });
  });

  it("links an activity picked from those near the event's date", async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    vi.spyOn(api, "settingsGet").mockResolvedValue(null);
    const race = { id: 42, name: "Club 10k", sport: "run", start_utc: "2024-05-05T09:00:00Z", tz_offset_s: 0, duration_s: 2400 };
    const list = vi.spyOn(api, "listActivities").mockResolvedValue([race as Activity]);
    component = mount(SeasonPane, { target: host, props: { onfitcp: () => {} } });

    await openNewEvent("10k");
    const select = field("Linked activity").querySelector("select")!;
    await vi.waitFor(() => expect(select.options).toHaveLength(2));
    expect(list).toHaveBeenCalledWith(expect.objectContaining({ limit: 200 }));
    expect(select.options[1].textContent).toContain("Club 10k");
    select.value = "a:42";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    save();

    await vi.waitFor(() => expect(events).toHaveLength(1));
    expect(events[0].activity_id).toBe(42);
    expect(events[0].group_id).toBeNull();
    await vi.waitFor(() => expect(host.querySelector('button[title="Open the linked activity"]')).not.toBeNull());
  });

  it("links a whole group, such as a triathlon", async () => {
    (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = {};
    vi.spyOn(api, "settingsGet").mockResolvedValue(null);
    vi.spyOn(api, "listActivities").mockResolvedValue([]);
    const today = new Date().toISOString();
    const combined = { id: 99, name: "Tri", sport: "other", start_utc: today, tz_offset_s: 0, duration_s: 7200 } as Activity;
    groupViews.set([
      {
        group: { id: 7, name: "Club tri", kind: "triathlon", notes_md: "", members: [], combined_id: 99 },
        combined,
        parts: [],
      },
    ]);
    component = mount(SeasonPane, { target: host, props: { onfitcp: () => {} } });

    await openNewEvent("Tri");
    const select = field("Linked activity").querySelector("select")!;
    await vi.waitFor(() => expect(select.querySelector('option[value="g:7"]')).not.toBeNull());
    expect(select.querySelector('option[value="g:7"]')!.textContent).toContain("Triathlon");
    select.value = "g:7";
    select.dispatchEvent(new Event("change", { bubbles: true }));
    save();

    await vi.waitFor(() => expect(events).toHaveLength(1));
    expect(events[0]).toMatchObject({ group_id: 7, activity_id: null });
    groupViews.set([]);
  });
});
