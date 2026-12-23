import { describe, expect, it } from "vitest";
import type { Activity, ImportMatch, StagedActivity } from "../src/api/client";
import { nextMergeStep, resolveMergeStep } from "../src/app/review";
import type { MergeRequest } from "../src/app/review";

const activity = (id: number, start: string): Activity => ({ id, start_utc: start, name: `Ride ${id}` }) as Activity;

const continues = (existing: Activity, id: number, start: string): StagedActivity => ({
  activity: activity(id, start),
  likely_duplicate: existing,
  matched: { existing: existing.id, kind: "continues" } as ImportMatch,
  from_library: false,
});

describe("merge queues", () => {
  // A ride saved in three parts, the middle one in the library: both
  // staged parts continue it.
  const middle = activity(1, "2025-05-01T08:00:00Z");
  const merged = activity(9, "2025-05-01T07:00:00Z");
  const before = continues(middle, 2, "2025-05-01T07:00:00Z");
  const after = continues(middle, 3, "2025-05-01T09:00:00Z");

  it("works a staged step out against the current review list", () => {
    expect(resolveMergeStep({ staged: 3 }, [before, after], new Set())?.ids).toEqual([1, 3]);
    // Merging the first part replaced the middle one: the last part now continues the merge.
    expect(resolveMergeStep({ staged: 3 }, [continues(merged, 3, after.activity.start_utc)], new Set([1, 2]))?.ids).toEqual([9, 3]);
  });

  it("skips a staged step whose activity is no longer waiting", () => {
    expect(resolveMergeStep({ staged: 2 }, [after], new Set([1, 2]))).toBeNull();
  });

  it("skips a step needing an activity an earlier merge removed", () => {
    const fixed: MergeRequest = { ids: [1, 3], mode: "join", label: null };
    expect(resolveMergeStep(fixed, [after], new Set())).toBe(fixed);
    expect(resolveMergeStep(fixed, [after], new Set([1, 2]))).toBeNull();
    // A stale match, as before the review list is reloaded.
    expect(resolveMergeStep({ staged: 3 }, [after], new Set([1, 2]))).toBeNull();
  });

  it("finds the next step that still calls for a merge", () => {
    const queue = [{ staged: 2 }, { staged: 4 }, { staged: 3 }];
    expect(nextMergeStep(queue, 0, [before, after], new Set())).toEqual({ index: 0, request: expect.objectContaining({ ids: [2, 1] }) });
    expect(nextMergeStep(queue, 1, [after], new Set([1, 2]))).toBeNull();
    expect(nextMergeStep(queue, 1, [continues(merged, 3, after.activity.start_utc)], new Set([1, 2]))?.index).toBe(2);
  });
});
