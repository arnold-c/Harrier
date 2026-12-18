// Activity groups, reloaded whenever data changes, and an index of them by
// the activities they hold.

import { derived, writable } from "svelte/store";
import type { Readable } from "svelte/store";
import { api, inTauri } from "../api/client";
import type { GroupView } from "../api/client";
import { groupIndex } from "../lib/groups";
import type { GroupIndex } from "../lib/groups";
import { dataVersion } from "./context";

export const groupViews = writable<GroupView[]>([]);
export const groups: Readable<GroupIndex> = derived(groupViews, groupIndex);

let seq = 0;

/** Loads the groups again. */
export async function refreshGroups(): Promise<void> {
  if (!inTauri()) return;
  const mine = ++seq;
  try {
    const list = await api.groupsList();
    if (mine === seq) groupViews.set(list);
  } catch {
    // Keep the last list; the next data change tries again.
  }
}

dataVersion.subscribe(() => void refreshGroups());
