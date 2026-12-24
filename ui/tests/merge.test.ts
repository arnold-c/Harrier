import { describe, expect, it } from "vitest";
import type { Activity, MergeFieldProposal, MergePlan, MergeStream } from "../src/api/bindings";
import {
  alignmentText,
  fieldDiffKind,
  guessMode,
  joinGaps,
  labelAsGroup,
  labelProblems,
  lapKey,
  lapOptions,
  lapRuleText,
  mergedSpan,
  mergeGroups,
  moved,
  nextFieldChoice,
  nextGroup,
  parseLabel,
  partStretch,
  pinnedDomain,
  relativeOffsets,
  setJoinGap,
  setRelativeOffset,
  allStreamsFrom,
  streamSourcesText,
  streamsFrom,
  suggestGroups,
  tidyLabel,
  traceMeans,
  unionBounds,
} from "../src/lib/merge";

function activity(id: number, start: string, duration_s: number): Activity {
  return {
    id,
    athlete_id: 1,
    start_utc: start,
    tz_offset_s: 0,
    sport: "bike",
    sub_sport: null,
    name: `Ride ${id}`,
    duration_s,
    moving_s: duration_s,
    distance_m: null,
    ascent_m: null,
    device: null,
    format: "fit",
    file_hash: null,
    source_path: null,
    rpe: null,
    weight_kg: null,
    workout_zone: null,
    workout_code: null,
    places: [],
    notes_md: "",
    manual: false,
    is_test: false,
  };
}

describe("stream sources", () => {
  const plan = (sources: Record<string, number>): MergePlan => ({
    mode: "combine",
    parts: [
      { activity: 1, offset_s: 0, alignment: { by: "first" } },
      { activity: 2, offset_s: 0, alignment: { by: "clock" } },
    ],
    sources,
    laps: { kind: "each" },
    field_choices: {},
  });
  const streams: MergeStream[] = [
    { key: "hr", unit: "", parts: [1, 2] },
    { key: "power", unit: "", parts: [1, 2] },
    { key: "lat", unit: "", parts: [1, 2] },
  ];
  const label = (id: number) => (id === 1 ? "Existing (GC)" : "Incoming #2 (FIT)");

  it("names the part every stream comes from", () => {
    // The FIT recording is preferred for every shared stream, though the GC one is the base.
    expect(streamSourcesText(plan({ hr: 2, power: 2, lat: 2 }), streams, label)).toBe("all from Incoming #2 (FIT)");
    expect(streamSourcesText(plan({}), streams, label)).toBe("all from Existing (GC)");
  });

  it("counts the streams from each part, in plan order", () => {
    expect(streamSourcesText(plan({ hr: 2 }), streams, label)).toBe("2 from Existing (GC), 1 from Incoming #2 (FIT)");
  });

  it("takes every stream a part has from it, leaving those it lacks", () => {
    const withCadence: MergeStream[] = [...streams, { key: "cadence", unit: "", parts: [1] }];
    expect(streamsFrom({ hr: 1, cadence: 1 }, withCadence, 2)).toEqual({ hr: 2, power: 2, lat: 2, cadence: 1 });
    expect(streamsFrom({ hr: 2, power: 2 }, withCadence, 1)).toEqual({ hr: 1, power: 1, lat: 1, cadence: 1 });
  });

  it("tells when every shared stream already comes from a part", () => {
    expect(allStreamsFrom(plan({}), streams, 1)).toBe(true);
    expect(allStreamsFrom(plan({}), streams, 2)).toBe(false);
    expect(allStreamsFrom(plan({ hr: 2, power: 2, lat: 2 }), streams, 2)).toBe(true);
    expect(allStreamsFrom(plan({ hr: 2 }), streams, 1)).toBe(false);
  });
});

describe("an Extend part's stretch", () => {
  const plan: MergePlan = {
    mode: "join",
    parts: [
      { activity: 1, offset_s: 0, alignment: { by: "first" } },
      { activity: 2, offset_s: 3700, alignment: { by: "clock" } },
    ],
    sources: {},
    laps: { kind: "each" },
    field_choices: {},
  };

  it("is the seconds of the preview the part fills", () => {
    expect(partStretch(plan, [3600, 1800], 1)).toEqual([0, 3600]);
    expect(partStretch(plan, [3600, 1800], 2)).toEqual([3700, 5500]);
    expect(partStretch(plan, [3600, 1800], 9)).toBeNull();
  });
});

describe("a Stack's extent", () => {
  const plan = (offsets: number[]): MergePlan => ({
    mode: "combine",
    parts: offsets.map((offset_s, i) => ({ activity: i + 1, offset_s, alignment: { by: "clock" } })),
    sources: {},
    laps: { kind: "each" },
    field_choices: {},
  });

  it("spans from the earliest start to the latest end", () => {
    expect(mergedSpan(plan([0, 0]), [3600, 600])).toBe(3600);
    expect(mergedSpan(plan([0, 3300]), [3600, 600])).toBe(3900);
    // Nudged before the base.
    expect(mergedSpan(plan([0, -300]), [3600, 600])).toBe(3900);
    expect(mergedSpan(plan([]), [])).toBe(0);
  });

  it("pins an axis from 0 to the end", () => {
    expect(pinnedDomain([0, 600], 3600)).toEqual([0, 3600]);
    expect(pinnedDomain([0, 4000], 3600)).toEqual([0, 4000]);
    expect(pinnedDomain([0, 600], null)).toEqual([0, 600]);
  });

  it("frames every part's route", () => {
    const a = { min_lat: 51, min_lon: -1, max_lat: 52, max_lon: 0 };
    const b = { min_lat: 50.5, min_lon: -0.5, max_lat: 51.5, max_lon: 0.5 };
    expect(unionBounds([a, null, b])).toEqual({ min_lat: 50.5, min_lon: -1, max_lat: 52, max_lon: 0.5 });
    expect(unionBounds([null])).toBeNull();
  });
});

describe("merge labels", () => {
  it("reads labels like A1", () => {
    expect(parseLabel(" a2 ")).toEqual({ group: "A", order: 2 });
    expect(parseLabel("B")).toEqual({ group: "B", order: null });
    expect(parseLabel("1A")).toBeNull();
    expect(parseLabel("")).toBeNull();
    expect(tidyLabel(" b 3")).toBe("B3");
    expect(tidyLabel(" ?? ")).toBe("??");
  });

  it("groups labelled activities by letter and position", () => {
    const labels = { 10: "B2", 11: "a2", 12: "A1", 13: "B1", 14: "C1", 15: "", 16: "a" };
    expect(mergeGroups(labels, [10, 11, 12, 13, 14, 15, 16])).toEqual([
      { group: "A", ids: [12, 11, 16] },
      { group: "B", ids: [13, 10] },
    ]);
  });

  it("points out labels that cannot work", () => {
    expect(labelProblems({ 1: "A1", 2: "a1", 3: "B1", 4: "x?" })).toEqual([
      "“x?” is not a label like A1",
      "A1 is used 2 times",
      "B has only one activity",
    ]);
    expect(labelProblems({ 1: "A1", 2: "A2", 3: "" })).toEqual([]);
  });

  it("suggests groups for recordings that look like one session", () => {
    const watch = activity(1, "2025-06-01T08:00:00Z", 3600);
    const edge = activity(2, "2025-06-01T08:00:20Z", 3550);
    const secondHalf = activity(3, "2025-06-01T09:10:00Z", 1800);
    const evening = activity(4, "2025-06-01T18:00:00Z", 1800);
    const run = { ...activity(5, "2025-06-01T08:05:00Z", 600), sport: "run" as const };
    expect(suggestGroups([evening, secondHalf, edge, watch, run], {})).toEqual({ 1: "A1", 2: "A2", 3: "A3" });
    // Labelled activities stay as they are.
    expect(suggestGroups([watch, edge, secondHalf], { 1: "A1" })).toEqual({ 1: "A1", 2: "B1", 3: "B2" });
  });

  it("labels a selection as the next free group", () => {
    expect(nextGroup({})).toBe("A");
    expect(nextGroup({ 1: "A1", 2: "C1" })).toBe("B");
    expect(labelAsGroup({ 1: "A1", 2: "A2" }, [5, 3])).toEqual({ 1: "A1", 2: "A2", 5: "B1", 3: "B2" });
    const all = Object.fromEntries(Array.from({ length: 26 }, (_, i) => [i, `${String.fromCharCode(65 + i)}1`]));
    expect(nextGroup(all)).toBe("AA");
  });
});

describe("merge plans", () => {
  it("guesses Combine for overlapping recordings and Join otherwise", () => {
    const a = activity(1, "2025-06-01T08:00:00Z", 3600);
    expect(guessMode([a, activity(2, "2025-06-01T08:00:30Z", 3500)])).toBe("combine");
    expect(guessMode([a, activity(3, "2025-06-01T09:10:00Z", 1800)])).toBe("join");
  });

  const plan: MergePlan = {
    mode: "join",
    parts: [
      { activity: 1, offset_s: 0, alignment: { by: "first" } },
      { activity: 2, offset_s: 160, alignment: { by: "clock" } },
      { activity: 3, offset_s: 210, alignment: { by: "sequence" } },
    ],
    sources: {},
    laps: { kind: "each" },
  };
  const lengths = [100, 50, 30];

  it("edits the gaps of a Join, moving later parts along", () => {
    expect(joinGaps(plan, lengths)).toEqual([0, 60, 0]);
    const closer = setJoinGap(plan, lengths, 1, 10);
    expect(closer.parts.map((p) => p.offset_s)).toEqual([0, 110, 160]);
    expect(closer.parts[1].alignment).toEqual({ by: "manual" });
    expect(closer.parts[2].alignment).toEqual({ by: "sequence" });
    expect(setJoinGap(plan, lengths, 2, -5).parts[2].offset_s).toBe(210);
  });

  it("moves a Combine part relative to the first", () => {
    const combine: MergePlan = { ...plan, mode: "combine", parts: plan.parts.map((p, i) => ({ ...p, offset_s: [30, 0, 45][i] })) };
    expect(relativeOffsets(combine)).toEqual([0, -30, 15]);
    const shifted = setRelativeOffset(combine, 1, -20.4);
    expect(relativeOffsets(shifted)).toEqual([0, -20, 15]);
    expect(shifted.parts[1].alignment).toEqual({ by: "manual" });
  });

  it("traces a placed recording in buckets", () => {
    const v = [1, 2, 3, NaN, 5, 6];
    // Placed 2 s in, over seconds 0–8 in four buckets of 2 s.
    expect(traceMeans(v, 2, 0, 8, 4)).toEqual([null, 1.5, 3, 5.5]);
  });

  it("offers rebuilt regular laps first, then recorded ones", () => {
    expect(lapRuleText({ by: "distance", metres: 1000 })).toBe("1 km");
    expect(lapRuleText({ by: "distance", metres: 1609.344 })).toBe("1 mi");
    expect(lapRuleText({ by: "distance", metres: 400 })).toBe("400 m");
    expect(lapRuleText({ by: "time", seconds: 300 })).toBe("5:00");

    const acts = [activity(1, "2025-06-01T08:00:00Z", 3600), activity(2, "2025-06-01T08:00:00Z", 3600), activity(3, "2025-06-01T08:00:00Z", 3600)];
    const km = { by: "distance" as const, metres: 1000 };
    const laps = [
      { count: 4, rule: null },
      { count: 12, rule: km },
      { count: 0, rule: null },
    ];
    const combine = lapOptions("combine", acts, laps);
    expect(combine.map((o) => o.key)).toEqual(["distance:1000", "part:1", "part:2"]);
    expect(combine[0].label).toBe("Every 1 km over the whole activity, as 2. Ride 2");
    expect(combine[2].label).toBe("The 12 laps of 2. Ride 2 (every 1 km)");
    const join = lapOptions("join", acts, [laps[1], laps[1], laps[0]]);
    expect(join.map((o) => o.key)).toEqual(["distance:1000", "each"]);
    expect(lapKey({ kind: "part", activity: 7 })).toBe("part:7");
  });

  it("reorders parts", () => {
    expect(moved([1, 2, 3], 2, -2)).toEqual([3, 1, 2]);
    expect(moved([1, 2, 3], 0, -1)).toEqual([1, 2, 3]);
  });

  it("describes alignments", () => {
    expect(alignmentText({ by: "streams", keys: ["hr", "power"], score: 0.934 })).toBe("matched on heart rate, power (r = 0.93)");
    expect(alignmentText({ by: "clock" })).toBe("by start time");
  });

  it("classifies 4-state field diffs and cycles choices on click", () => {
    const proposal = (
      field: MergeFieldProposal["field"],
      baseEmpty: boolean,
      gcEmpty: boolean,
      conflict: boolean,
    ): MergeFieldProposal => ({
      field,
      conflict,
      recommended: { kind: "part", activity: baseEmpty ? 2 : 1 },
      reason: "",
      values: [
        { activity: 1, display: baseEmpty ? "" : "A", empty: baseEmpty, edited: false },
        { activity: 2, display: gcEmpty ? "" : "B", empty: gcEmpty, edited: false },
      ],
    });

    expect(fieldDiffKind(proposal("rpe", false, true, false))).toBe("existing_only");
    expect(fieldDiffKind(proposal("weight", true, false, false))).toBe("incoming_only");
    expect(fieldDiffKind(proposal("notes", false, false, true))).toBe("conflict");
    expect(fieldDiffKind(proposal("sport", false, false, false))).toBe("agree");

    const rpeConflict = proposal("rpe", false, false, true);
    expect(nextFieldChoice(rpeConflict, { kind: "part", activity: 1 })).toEqual({ kind: "part", activity: 2 });
    expect(nextFieldChoice(rpeConflict, { kind: "part", activity: 2 })).toEqual({ kind: "part", activity: 1 });

    const notesConflict = proposal("notes", false, false, true);
    expect(nextFieldChoice(notesConflict, { kind: "part", activity: 2 })).toEqual({ kind: "combine" });
    expect(nextFieldChoice(notesConflict, { kind: "combine" })).toEqual({ kind: "part", activity: 1 });
  });
});
