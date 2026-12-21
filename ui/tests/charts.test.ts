import { get, readable, writable } from "svelte/store";
import { describe, expect, it } from "vitest";
import { chartType } from "../src/charts/registry";
import { aetVerdict, offersAnt, zoneLabel } from "../src/charts/activity-summary";
import type { ChartContext, ChosenRange } from "../src/charts/types";
import { padRange } from "../src/charts/laps";
import { nearestIndex, smooth, zoneBands, zoneKindOf, zoneRange, zoomAfterUpdate } from "../src/charts/util";

function ctx(over: Partial<ChartContext> = {}): ChartContext {
  return {
    units: "metric",
    unitsFor: () => "metric",
    theme: "light",
    xAxis: "time",
    hover: readable(null),
    selection: readable(null),
    setHover() {},
    setSelection() {},
    setXAxis() {},
    openActivity() {},
    activity: { id: 7, sport: "bike", date: "2025-06-01" },
    range: { from: "2025-01-01", to: "2025-06-30" },
    season: null,
    fetch: async () => [],
    ...over,
  };
}

describe("aerobic threshold test", () => {
  it("finds the aerobic threshold at 3.5–5 % drift", () => {
    expect(aetVerdict(2.1).found).toBe(false);
    expect(aetVerdict(2.1).text).toMatch(/higher/);
    expect(aetVerdict(3.5).found).toBe(true);
    expect(aetVerdict(5).found).toBe(true);
    expect(aetVerdict(6.2).text).toMatch(/lower/);
  });

  it("offers AnT on tests and efforts above LTHR", () => {
    expect(offersAnt({ ant_hr: 160, ant_hr_over_lthr: -5 }, false)).toBe(false);
    expect(offersAnt({ ant_hr: 160, ant_hr_over_lthr: -5 }, true)).toBe(true);
    expect(offersAnt({ ant_hr: 170, ant_hr_over_lthr: 3 }, false)).toBe(true);
    expect(offersAnt({ ant_hr: 170 }, false)).toBe(false);
    expect(offersAnt({}, true)).toBe(false);
  });
});

describe("workout zones", () => {
  it("names a zone after the activity's zone set, else generically", () => {
    const ua = ["Z1 Recovery (UA recovery)", "Z2 Easy aerobic (UA 1)", "Z3 Aerobic, up to AeT (UA 2)"];
    expect(zoneLabel(3, ua)).toBe("Z3 Aerobic, up to AeT (UA 2)");
    expect(zoneLabel(3, null)).toBe("Z3 Tempo");
    expect(zoneLabel(6, ua)).toBe("Z6 Anaerobic");
  });

  it("asks for the activity's zones", () => {
    const c = chartType("activity-summary")!;
    expect(c.requests(c.defaultConfig, ctx())).toEqual([{ kind: "activity-zones", activity: 7 }]);
  });
});

describe("zone labels", () => {
  it("divides speed by pace zones and labels them as pace", () => {
    expect(zoneKindOf("speed")).toBe("pace");
    expect(zoneKindOf("cadence")).toBeNull();
    expect(zoneRange("hr", { from: 150, to: 170.4 }, "metric")).toBe("150–170");
    expect(zoneRange("power", { from: 300, to: Infinity }, "metric")).toBe("300–");
    expect(zoneRange("pace", { from: 0, to: 1000 / 330 }, "metric")).toBe("–5:30 /km");
    expect(zoneRange("pace", { from: 1000 / 330, to: 1000 / 300 }, "metric")).toBe("5:30–5:00 /km");
  });
});

describe("chart requests", () => {
  it("time in preferred zones reads the tiz metrics", () => {
    const c = chartType("distribution")!;
    const metrics = (scope: string) =>
      c.requests({ ...c.defaultConfig, channel: "zones", scope }, ctx()).map((r) => (r.kind === "metric-series" ? [r.metric, r.aggregation, r.from] : r.kind));
    expect(metrics("activity")[0]).toEqual(["tiz_1", "none", "2025-06-01"]);
    expect(metrics("range")[6]).toEqual(["tiz_7", "month", "2025-01-01"]);
    expect(c.requests({ ...c.defaultConfig, channel: "speed", scope: "range" }, ctx())[0]).toMatchObject({ metric: "tiz_pace_1" });
  });

  it("activity series asks for streams, laps, distance a second and zones", () => {
    const c = chartType("activity-series")!;
    const reqs = c.requests({ ...c.defaultConfig, panels: [["hr"], ["power", "speed"]] }, ctx());
    expect(reqs.map((r) => r.kind)).toEqual(["streams", "laps", "streams", "zones", "zones", "zones"]);
    expect(reqs[2]).toMatchObject({ channels: ["distance"], max_points: 1_000_000 });
    expect(reqs.flatMap((r) => (r.kind === "zones" ? [r.zone_kind] : []))).toEqual(["hr", "power", "pace"]);
    expect(reqs[0]).toMatchObject({ kind: "streams", activity: 7, channels: ["hr", "power", "speed"], max_points: 3000 });
  });

  it("activity series fetches pace as speed, with pace zones once", () => {
    const c = chartType("activity-series")!;
    const reqs = c.requests({ ...c.defaultConfig, panels: [["pace", "gap_pace"], ["speed"]] }, ctx());
    expect(reqs[0]).toMatchObject({ kind: "streams", channels: ["speed", "gap_speed"] });
    expect(reqs.flatMap((r) => (r.kind === "zones" ? [r.zone_kind] : []))).toEqual(["pace"]);
  });

  it("smoothing requests every sample", () => {
    const c = chartType("activity-series")!;
    const [streams] = c.requests({ ...c.defaultConfig, smoothing: 30 }, ctx());
    expect(streams).toMatchObject({ max_points: 200000 });
  });

  it("activity charts ask for nothing without an activity", () => {
    for (const id of ["activity-series", "laps-table", "sets-table"]) {
      expect(chartType(id)!.requests(chartType(id)!.defaultConfig, ctx({ activity: null }))).toEqual([]);
    }
  });

  it("mean-max uses the season when chosen", () => {
    const c = chartType("mean-max")!;
    const [req] = c.requests({ ...c.defaultConfig, scope: "season", show_cp: false }, ctx({ season: 3 }));
    expect(req).toMatchObject({ kind: "mean-max", scope: { type: "season", season: 3 } });
  });
});

describe("segment charts", () => {
  it("are offered only on segment pages and ask about the segment", async () => {
    const { chartsFor } = await import("../src/charts/registry");
    const ids = chartsFor("segments").map((c) => c.id);
    expect(ids).toEqual(["segment-map", "segment-progression", "segment-efforts", "segment-overlay"]);
    expect(chartsFor("activities").some((c) => c.id.startsWith("segment-"))).toBe(false);
    const seg = ctx({ activity: null, segment: { id: 4, sport: "bike" } });
    expect(chartType("segment-map")!.requests({}, seg)).toEqual([
      { kind: "segment", segment: 4 },
      { kind: "segment-efforts", segment: 4 },
    ]);
    expect(chartType("segment-progression")!.requests({}, seg).map((r) => r.kind)).toEqual(["segment-efforts", "annotations"]);
    for (const id of ids) expect(chartType(id)!.requests(chartType(id)!.defaultConfig, ctx())).toEqual([]);
    expect(chartType("segment-overlay")!.defaultConfig).toMatchObject({ channel: "gap" });
  });
});

describe("overview charts", () => {
  it("pmc asks for each lens and annotations in the range", () => {
    const c = chartType("pmc")!;
    const reqs = c.requests({ ...c.defaultConfig, lenses: ["bike", "lift"], project_planned: false }, ctx());
    expect(reqs.map((r) => r.kind)).toEqual(["pmc", "pmc", "annotations"]);
    expect(reqs[1]).toMatchObject({ lens: "lift", from: "2025-01-01", to: "2025-06-30", load_model: "coggan", include_planned: false });
  });

  it("pmc projects planned workouts past the range when asked", async () => {
    const { pmcEnd } = await import("../src/charts/trends");
    expect(pmcEnd({ project_planned: true, days_ahead: 42 }, "2025-06-30", "2025-06-20")).toBe("2025-08-01");
    expect(pmcEnd({ project_planned: true, days_ahead: 7 }, "2025-06-30", "2025-06-20")).toBe("2025-06-30");
    expect(pmcEnd({ project_planned: false, days_ahead: 42 }, "2025-06-30", "2025-06-20")).toBe("2025-06-30");
    // A season that ended before today keeps its own end.
    expect(pmcEnd({ project_planned: true, days_ahead: 42 }, "2025-06-30", "2025-07-15")).toBe("2025-06-30");
    const c = chartType("pmc")!;
    const reqs = c.requests(c.defaultConfig, ctx());
    expect(reqs[0]).toMatchObject({ kind: "pmc", include_planned: true });
    expect(reqs[reqs.length - 1]).toMatchObject({ kind: "annotations", to: (reqs[0] as { to: string }).to });
  });

  it("date charts keep their zoom when only the data refreshes", () => {
    const zoom: [Date, Date] = [new Date("2025-02-01"), new Date("2025-03-01")];
    expect(zoomAfterUpdate(zoom, { lenses: ["combined"] }, { lenses: ["combined"] })).toBe(zoom);
    expect(zoomAfterUpdate(zoom, { lenses: ["combined"] }, { lenses: ["bike"] })).toBeNull();
  });

  it("pmc draws planned days dashed", () => {
    const el = document.createElement("div");
    const c = chartType("pmc")!;
    const points = [
      { date: "2025-01-01", load: 80, ctl: 40, atl: 55, tsb: -15, projected: false },
      { date: "2025-01-02", load: 60, ctl: 41, atl: 56, tsb: -15, projected: false },
      { date: "2025-01-03", load: 90, ctl: 42, atl: 60, tsb: -15, projected: true },
      { date: "2025-01-04", load: 0, ctl: 41, atl: 52, tsb: -18, projected: true },
    ];
    const chart = c.mount(el, [{ kind: "pmc" as const, lens: "combined", points }], c.defaultConfig, ctx());
    expect(el.querySelectorAll("path.projected").length).toBe(1);
    expect(el.querySelector("line.today")).not.toBeNull();
    chart.destroy();
  });

  it("pmc asks for each lens under each load model it compares", () => {
    const c = chartType("pmc")!;
    const reqs = c.requests(
      { ...c.defaultConfig, lenses: ["bike", "run"], load_models: ["coggan", "trimp"], show_annotations: false },
      ctx(),
    );
    expect(reqs.map((r) => (r.kind === "pmc" ? `${r.lens}/${r.load_model}` : r.kind))).toEqual([
      "bike/coggan",
      "bike/trimp",
      "run/coggan",
      "run/trimp",
    ]);
  });

  it("every built-in chart's default config fits its schema", async () => {
    const { checkConfig } = await import("../src/layout/page");
    for (const id of ["pmc", "metric-trend", "scatter", "weight-trend", "strength-progress"]) {
      const c = chartType(id)!;
      expect(checkConfig(c.configSchema, c.defaultConfig), id).toEqual([]);
    }
  });

  it("rolling means look back over days", async () => {
    const { rollingMean } = await import("../src/charts/trends");
    const d = (n: number) => new Date(2025, 0, n);
    const r = rollingMean([{ date: d(1), value: 10 }, { date: d(2), value: 20 }, { date: d(10), value: 30 }], 3);
    expect(r.map((p) => p.value)).toEqual([10, 15, 30]);
  });
});

describe("laps and a group's parts", () => {
  const lap = (idx: number, start_s: number, end_s: number) => ({ idx, start_s, end_s, trigger: null });
  const part = (idx: number, start_s: number, end_s: number, name: string, sport: "swim" | "bike" | null) => ({
    idx,
    start_s,
    end_s,
    name,
    role: sport ? ("leg" as const) : ("transition" as const),
    activity_id: sport ? idx + 10 : null,
    sport,
  });
  // A swim in one lap, a transition with none, a bike in two.
  const laps = [lap(0, 0, 600), lap(1, 690, 1290), lap(2, 1290, 1890)];
  const parts = [part(0, 0, 600, "Swim", "swim"), part(1, 600, 690, "T1", null), part(2, 690, 1890, "Bike", "bike")];
  // Distance a second: nothing for the swim's first 10 s, then 2 m/s.
  const distance = Float32Array.from({ length: 1891 }, (_, i) => (i < 10 ? Number.NaN : (i - 10) * 2));

  it("nests laps in their parts, leaving out a part's single lap", async () => {
    const { nestLaps } = await import("../src/charts/laps");
    const { nested, loose } = nestLaps(laps, parts);
    expect(nested.map((n) => [n.part.name, n.laps.map((l) => l.idx)])).toEqual([
      ["Swim", []],
      ["T1", []],
      ["Bike", [1, 2]],
    ]);
    expect(loose).toEqual([]);
  });

  it("places laps on the distance axis by the distance covered", async () => {
    const { rangeToX, secondsToX, coveredMetres } = await import("../src/charts/laps");
    expect(rangeToX(laps[1], "time", null)).toEqual([690, 1290]);
    expect(rangeToX(laps[1], "distance", distance)).toEqual([1360, 2560]);
    // Before any distance, the first known after it.
    expect(secondsToX(0, "distance", distance)).toBe(0);
    expect(rangeToX(laps[1], "distance", null)).toBeNull();
    expect(coveredMetres(laps[2], distance)).toBe(1200);
  });

  it("the laps table puts each part above its own laps", () => {
    const el = document.createElement("div");
    const c = chartType("laps-table")!;
    const data = [
      { kind: "laps" as const, laps, parts },
      { kind: "streams" as const, x_axis: "time" as const, length: 1891, series: [{ channel: "distance" as const, x: Float32Array.from(distance.keys()), y: distance }] },
      { kind: "activity-efforts" as const, efforts: [] },
    ];
    const hovered: ({ start_s: number; end_s: number } | null)[] = [];
    const chosen = writable<ChosenRange[]>([]);
    const choices: ([number, number] | null)[] = [];
    const choose = (items: ChosenRange[], range: [number, number] | null) => {
      chosen.set(items);
      choices.push(range);
    };
    const t = c.mount(el, data, {}, ctx({ setHoverRange: (r) => hovered.push(r), chosen, choose }));
    const trs = [...el.querySelectorAll<HTMLTableRowElement>("tbody tr")];
    expect(trs.map((tr) => tr.querySelector("td")!.textContent!.trim())).toEqual(["Swim", "T1", "Bike", "Lap 1", "Lap 2"]);
    trs[3].dispatchEvent(new MouseEvent("mouseenter"));
    trs[3].dispatchEvent(new MouseEvent("mouseleave"));
    expect(hovered).toEqual([{ start_s: 690, end_s: 1290 }, null]);
    // Clicking a row chooses it for every page; shift-click adds the run to it.
    trs[3].click();
    expect(get(chosen).map((r) => r.key)).toEqual(["lap:1"]);
    expect(choices.at(-1)).toEqual([690, 1290]);
    expect(trs[3].style.background).toBe("var(--selection)");
    trs[4].dispatchEvent(new MouseEvent("click", { shiftKey: true }));
    expect(get(chosen).map((r) => r.label)).toEqual(["Lap 1", "Lap 2"]);
    // Chosen elsewhere shows here, and Clear unchooses.
    chosen.set([{ key: "part:0", label: "Swim", start_s: 0, end_s: 600 }]);
    expect(trs[0].style.background).toBe("var(--selection)");
    expect(trs[3].style.background).not.toBe("var(--selection)");
    el.querySelector<HTMLButtonElement>("button.laps-clear")!.click();
    expect(get(chosen)).toEqual([]);
    expect(choices.at(-1)).toBeNull();
    t.destroy();
  });

  it("the plots show the parts along the x axis and a laps table that picks and zooms", () => {
    const el = document.createElement("div");
    el.style.position = "absolute";
    document.body.appendChild(el);
    const c = chartType("activity-series")!;
    const streams = {
      kind: "streams" as const,
      x_axis: "time" as const,
      length: 1891,
      series: [{ channel: "hr" as const, x: Float32Array.from({ length: 1891 }, (_, i) => i), y: new Float32Array(1891).fill(120) }],
    };
    const distStreams = { ...streams, series: [{ channel: "distance" as const, x: streams.series[0].x, y: distance }] };
    const selections: ([number, number] | null)[] = [];
    const zooms: ([number, number] | null)[] = [];
    const hoverRange = writable<{ start_s: number; end_s: number } | null>(null);
    const chosen = writable<ChosenRange[]>([]);
    const choose = (items: ChosenRange[], range: [number, number] | null) => {
      chosen.set(items);
      selections.push(range);
      zooms.push(range ? padRange(range) : null);
    };
    const chart = c.mount(
      el,
      [streams, { kind: "laps" as const, laps, parts }, distStreams],
      c.defaultConfig,
      ctx({ setSelection: (s) => selections.push(s), setZoom: (z) => zooms.push(z), hoverRange, setHoverRange: (r) => hoverRange.set(r), chosen, choose }),
    );
    chart.resize(800, 300);
    // The laps table sits left of the plots.
    const svg = el.querySelector("svg")!;
    expect(el.querySelector<HTMLElement>(".laps-panel")!.style.left).toBe("0px");
    expect(svg.style.left).toBe("210px");
    expect(svg.getAttribute("width")).toBe("590");
    expect([...el.querySelectorAll("g.parts title")].map((t) => t.textContent)).toEqual(["Swim · 10:00", "T1 · 1:30", "Bike · 20:00"]);
    const rows = [...el.querySelectorAll<HTMLElement>(".laps-panel .lap-row")];
    expect(rows.map((r) => r.querySelector(".lap-name")!.textContent)).toEqual(["Swim", "T1", "Bike", "Lap 1", "Lap 2"]);
    // Hovering a row lights its stretch up, as does hovering it in another list.
    const band = () => Number(el.querySelector("rect.lap-hover")!.getAttribute("width"));
    expect(band()).toBe(0);
    rows[2].dispatchEvent(new MouseEvent("mouseenter"));
    expect(get(hoverRange)).toEqual({ start_s: 690, end_s: 1890 });
    expect(band()).toBeGreaterThan(0);
    expect(rows[2].classList.contains("hovered")).toBe(true);
    rows[2].dispatchEvent(new MouseEvent("mouseleave"));
    expect(band()).toBe(0);
    hoverRange.set({ start_s: 0, end_s: 600 });
    expect(el.querySelector(".lap-row.hovered .lap-name")!.textContent).toBe("Swim");
    hoverRange.set(null);
    rows[4].click();
    expect(selections.at(-1)).toEqual([1290, 1890]);
    expect(zooms.at(-1)).toEqual([1260, 1920]);
    expect(get(chosen)).toEqual([{ key: "lap:2", label: "Lap 2", start_s: 1290, end_s: 1890 }]);
    const chosenRow = () => [...el.querySelectorAll<HTMLElement>(".laps-panel .lap-row")].find((r) => r.style.background === "var(--selection)");
    expect(chosenRow()?.dataset.key).toBe("lap:2");
    // Laps chosen in another list show here too, and Clear unchooses them.
    chosen.set([{ key: "part:0", label: "Swim", start_s: 0, end_s: 600 }]);
    expect(chosenRow()?.dataset.key).toBe("part:0");
    [...el.querySelectorAll<HTMLButtonElement>(".laps-panel button")].find((b) => b.textContent === "Clear")!.click();
    expect(get(chosen)).toEqual([]);
    expect(zooms.at(-1)).toBeNull();
    // Folding the table gives the plots its width.
    el.querySelector<HTMLButtonElement>(".laps-toggle")!.click();
    expect(el.querySelectorAll(".laps-panel .lap-row")).toHaveLength(0);
    expect(el.querySelector("svg")!.style.left).toBe("22px");
    chart.destroy();
    el.remove();
  });
});

describe("activity series mounting", () => {
  it("keeps the tile body's own positioning and skips zero-size renders", () => {
    const el = document.createElement("div");
    el.style.position = "absolute";
    document.body.appendChild(el);
    const c = chartType("activity-series")!;
    const streams = {
      kind: "streams" as const,
      x_axis: "time" as const,
      length: 3,
      series: [{ channel: "hr" as const, x: Float32Array.from([0, 1, 2]), y: Float32Array.from([100, 110, 120]) }],
    };
    const chart = c.mount(el, [streams], c.defaultConfig, ctx());
    expect(el.style.position).toBe("absolute");
    // A collapsed tile must not draw negative sizes.
    chart.resize(0, 0);
    const negative = [...el.querySelectorAll("rect")].filter((r) => Number(r.getAttribute("height")) < 0);
    expect(negative).toEqual([]);
    chart.destroy();
  });

  it("pmc renders interactive zoom overlay and tooltip element, and kalman-cp renders smoothly", () => {
    const el = document.createElement("div");
    el.style.position = "absolute";
    const pmcChart = chartType("pmc")!;
    const pmcData = [
      {
        kind: "pmc" as const,
        lens: "combined",
        points: [
          { date: "2025-01-01", load: 80, ctl: 40, atl: 55, tsb: -15 },
          { date: "2025-01-02", load: 0, ctl: 39, atl: 48, tsb: -9 },
          { date: "2025-01-03", load: 110, ctl: 42, atl: 58, tsb: -16 },
        ],
      },
    ];
    const p = pmcChart.mount(el, pmcData, pmcChart.defaultConfig, ctx());
    expect(el.style.position).toBe("absolute");
    expect(el.querySelector("rect.zoom-overlay")).not.toBeNull();
    expect(el.querySelector(".chart-tooltip")).not.toBeNull();
    p.destroy();

    const kChart = chartType("kalman-cp")!;
    const kData = [
      {
        kind: "kalman-cp" as const,
        sport: "bike" as const,
        window_days: 60,
        points: [
          { date: "2025-01-01", cp: 265, cp_sd: 8, w_prime: 21000, w_prime_sd: 1500, pmax: 1050, pmax_sd: 50, raw_cp: 268 },
          { date: "2025-01-08", cp: 270, cp_sd: 7, w_prime: 21500, w_prime_sd: 1400, pmax: 1060, pmax_sd: 45, raw_cp: 272 },
        ],
      },
    ];
    const k = kChart.mount(el, kData, kChart.defaultConfig, ctx());
    expect(el.querySelector("rect.zoom-overlay")).not.toBeNull();
    expect(el.querySelector(".chart-tooltip")).not.toBeNull();
    k.destroy();

    const zhChart = chartType("zone-history")!;
    const zhData = [
      {
        kind: "zone-history" as const,
        sport: "bike" as const,
        zone_kind: "power" as const,
        segments: [
          {
            from: "2025-01-01",
            to: "2025-06-01",
            zone_names: ["Z1", "Z2", "Z3", "Z4"],
            bounds: [0, 140, 195, 255],
            threshold_value: 260,
            threshold_label: "CP",
          },
          {
            from: "2025-06-01",
            to: "2025-12-31",
            zone_names: ["Z1", "Z2", "Z3", "Z4"],
            bounds: [0, 155, 210, 275],
            threshold_value: 280,
            threshold_label: "CP",
          },
        ],
      },
    ];
    const zh = zhChart.mount(el, zhData, zhChart.defaultConfig, ctx());
    expect(el.querySelectorAll("rect.zone-band").length).toBe(8);
    expect(el.querySelector("path.active-threshold-line")).not.toBeNull();
    zh.destroy();
  });
});

describe("chart helpers", () => {
  it("smooths without bridging gaps", () => {
    const x = Float32Array.from([0, 1, 2, 3, 4]);
    const y = Float32Array.from([10, 20, NaN, 30, 40]);
    const s = smooth(x, y, 2);
    expect(Array.from(s.slice(0, 2))).toEqual([10, 15]);
    expect(Number.isNaN(s[2])).toBe(true);
    expect(s[4]).toBe(35);
  });

  it("finds the nearest sample", () => {
    expect(nearestIndex([0, 10, 20], 14)).toBe(1);
    expect(nearestIndex([0, 10, 20], 16)).toBe(2);
  });

  it("turns zone bounds into bands", () => {
    const bounds = [{ value: 0 }, { percent: 55, of: "cp" as const }, { percent: 75, of: "cp" as const }];
    const bands = zoneBands({ id: null, sport: null, sub_sport: null, kind: "power", bounds, names: ["Z1", "Z2", "Z3"], valid_from: "2025-01-01", source: "" }, [0, 165, 225]);
    expect(bands.map((b) => [b.from, b.to])).toEqual([[0, 165], [165, 225], [225, Infinity]]);
  });
});
