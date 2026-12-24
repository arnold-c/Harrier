<script lang="ts">
  // The activity list, newest first. Exposes a compact search bar (supporting
  // plain text search or JS/Python-like `=` / `?` filter expressions) with all
  // dropdown filters folded into a collapsible drawer supporting per-criterion
  // AND / OR / XOR + NOT combination, used workout codes, data streams,
  // segments, and routes.
  import { onMount, tick, untrack } from "svelte";
  import { api, errorMessage, inTauri } from "../../api/client";
  import type { Activity, ActivitySearchEntry, Season, SegmentInfo, Sport } from "../../api/client";
  import { onActions, runAction } from "../../app/actions";
  import { openReview, pendingMergesByActivity } from "../../app/review";
  import { escapeClose } from "../../lib/escape";
  import {
    QUERY_COLLECTION_DOCS,
    QUERY_FIELD_DOCS,
    QUERY_STREAM_DOCS,
    buildActivityQueryContext,
    clausesToExpression,
    compileActivityQuery,
    evaluateFilterClauses,
    isExpressionQuery,
    looksLikeExpression,
    stripQueryPrefix,
    type CombineOp,
    type FilterClause,
  } from "../../lib/activity-query";
  import { activitySportColour, activitySportKey, sportDef, sports } from "../../lib/sports.svelte";
  import { OTHER_SPORT_FILTER, equipmentChoices, equipmentFilter, heldNames, itemFilter, missingFilter } from "../../lib/equipment";
  import { equipment } from "../../lib/equipment.svelte";
  import {
    SPORT_COLOURS,
    WORKOUT_ZONES,
    activityDate,
    activityTime,
    addDays,
    distance,
    duration,
    placeName,
    subSportLabel,
  } from "../../lib/format";
  import { resolvePeriodBounds } from "../../lib/period-picker";
  import type { PeriodValue } from "../../lib/period-picker";
  import {
    candidateActivityIds,
    candidateFor,
    discoverRoutes,
    routeCandidates,
    routeCandidatesOnly,
    sessionSkippedRouteActivities,
    visibleCandidates,
  } from "../../lib/segments";
  import {
    ACTIVE_ONLY,
    activityListLimit,
    activityStages,
    bumpData,
    dataVersion,
    pickedActivities,
    selectedActivity,
    showEquipmentInList,
    sportUnits,
  } from "../../state/context";
  import { askConfirm, notify } from "../../lib/ask";
  import { deleteEach, deleteQuestion, nextAfterRemoving } from "../../lib/deleting";
  import { foldGroups, groupOf, kindTitle, memberName, pickAfterClick, planGrouping, visibleIds } from "../../lib/groups";
  import type { GroupView } from "../../api/client";
  import { groups } from "../../state/groups";
  import PeriodPicker from "./PeriodPicker.svelte";
  import BulkEditDialog from "./BulkEditDialog.svelte";
  import ContextMenu from "../../app/ContextMenu.svelte";

  const STREAM_OPTIONS: { key: string; label: string }[] = [
    { key: "power", label: "Power" },
    { key: "hr", label: "HR" },
    { key: "cadence", label: "Cadence" },
    { key: "speed", label: "Speed" },
    { key: "alt", label: "Alt" },
    { key: "gps", label: "GPS" },
  ];

  const EXPR_EXAMPLES: { label: string; query: string }[] = [
    {
      label: "Power + HR, has RPE & workout, no cadence",
      query: 'data(["power", "hr"]) && exists(["rpe", "workout_code"]) && !data("cadence")',
    },
    {
      label: "Functional .map() + .exists over fields",
      query: '["rpe", "workout_code"].map(s => s.exists).every(Boolean) && rpe >= 7',
    },
    {
      label: "Season regex & workout match",
      query: 'season("phase.*") && workout("5x10")',
    },
    {
      label: "Segment or route filter",
      query: 'segments.some(s => /hill/i.test(s)) || route("loop")',
    },
    {
      label: "Rides without a bike, or with another sport's equipment",
      query: '(sport == "bike" && !bike.exists) || equipment_sports.some(s => s != sport)',
    },
  ];

  type ClauseKey = "period" | "sport" | "streams" | "segment" | "route" | "equipment" | "workout" | "rpe" | "zone" | "tests";

  const DEFAULT_OPS: Record<ClauseKey, CombineOp> = {
    period: "and",
    sport: "and",
    streams: "and",
    segment: "and",
    route: "and",
    equipment: "and",
    workout: "and",
    rpe: "and",
    zone: "and",
    tests: "and",
  };

  const DEFAULT_NEG: Record<ClauseKey, boolean> = {
    period: false,
    sport: false,
    streams: false,
    segment: false,
    route: false,
    equipment: false,
    workout: false,
    rpe: false,
    zone: false,
    tests: false,
  };

  let filtersOpen = $state(false);
  let helpOpen = $state(false);
  let expandedSearchOpen = $state(false);
  let expandedSearchEl: HTMLTextAreaElement | undefined = $state();
  let floatPos = $state<{ x: number; y: number } | null>(null);
  let floatDrag: { startX: number; startY: number; origX: number; origY: number } | null = null;
  let exprToggle = $state(false);
  let text = $state("");
  // "" for all, "bike" for a sport, "bike/road" for one of its sub-sports;
  // the user's own sports by their keys too.
  let kind = $state("");
  const sport = $derived(kind.split("/")[0]);
  const subSport = $derived(kind.split("/")[1] ?? null);
  /** The built-in sport the chosen sport counts as, for the backend's filter. */
  const serverSports = $derived.by((): Sport[] => {
    const def = sport ? sportDef(sport) : undefined;
    return def ? [def.base] : [];
  });
  /**
   * Whether the backend's sport filter cannot tell the chosen sport apart:
   * it is one of the user's own, or a built-in one some of theirs count as.
   */
  const ownSportsShareFilter = $derived(
    serverSports.length > 0 && sports.all.some((d) => !d.builtin && d.base === serverSports[0]),
  );
  // Selected period: "All years", a calendar year, or an Overview season/block/phase.
  let period = $state<PeriodValue>({ kind: "all" });
  let availableYears = $state<string[]>([]);
  let seasons = $state<Season[]>([]);
  const periodBounds = $derived(resolvePeriodBounds(period, seasons));
  let jumpDate = $state("");
  let jumpAnchorDate = $state("");
  let rpe = $state("");
  let zone = $state("");
  let code = $state("");
  let testsOnly = $state(false);
  let selectedStreams = $state<string[]>([]);
  let streamMatchMode = $state<"all" | "any">("all");
  let selectedSegmentId = $state("");
  let selectedRouteId = $state("");
  /** The equipment filter: an item, a category missing, or equipment of another sport (see lib/equipment). */
  let gearFilter = $state("");
  const equipmentById = $derived(new Map(equipment.all.map((e) => [e.id, e])));
  const gearChoices = $derived(equipmentChoices(equipment.all));
  let clauseOps = $state<Record<ClauseKey, CombineOp>>({ ...DEFAULT_OPS });
  let clauseNeg = $state<Record<ClauseKey, boolean>>({ ...DEFAULT_NEG });

  let unconfirmedOnly = $state(false);
  let pendingMergesOnly = $state(false);
  let unconfirmedActivityIds = $state<Set<number>>(new Set());
  let usedWorkoutCodes = $state<string[]>([]);
  let allSegments = $state<SegmentInfo[]>([]);
  let searchIndex = $state<ActivitySearchEntry[]>([]);

  const partialSegments = $derived(allSegments.filter((s) => !s.is_route));
  const routeSegments = $derived(allSegments.filter((s) => Boolean(s.is_route)));
  const segmentsById = $derived(new Map(allSegments.map((s) => [s.id, s])));
  const searchIndexById = $derived(new Map(searchIndex.map((e) => [e.activity_id, e])));

  const pendingMergeCount = $derived($pendingMergesByActivity.size);

  // Route discovery: the candidates' activities, for the "potential routes" filter.
  let discovering = $state(false);
  const shownCandidates = $derived(visibleCandidates($routeCandidates ?? [], $sessionSkippedRouteActivities));
  const candidateIds = $derived(candidateActivityIds(shownCandidates));

  async function discoverRoutesInList() {
    discovering = true;
    try {
      await discoverRoutes(api.segmentsDiscoverRoutes);
      cancelLocate();
      routeCandidatesOnly.set(true);
      error = null;
    } catch (e) {
      error = errorMessage(e);
    } finally {
      discovering = false;
    }
  }

  /** The ids the list is limited to by the merge and route toggles, or `null` for no limit. */
  const onlyIds = $derived.by(() => {
    const limits = [
      pendingMergesOnly ? new Set($pendingMergesByActivity.keys()) : null,
      $routeCandidatesOnly ? candidateIds : null,
    ].filter((s): s is Set<number> => s !== null);
    if (limits.length === 0) return null;
    const [first, ...rest] = limits;
    return new Set([...first].filter((id) => rest.every((s) => s.has(id))));
  });

  // Extra/custom recorded stream keys found in the user's library beyond standard streams.
  const extraStreamKeys = $derived.by(() => {
    const standard = new Set(QUERY_STREAM_DOCS.map((d) => d.name));
    standard.add("lat");
    standard.add("lon");
    const found = new Set<string>();
    for (const e of searchIndex) {
      for (const s of e.streams) {
        const low = s.toLowerCase();
        if (!standard.has(low)) found.add(low);
      }
    }
    return [...found].sort();
  });

  const exprMode = $derived(exprToggle || isExpressionQuery(text));
  const exprHint = $derived(!exprMode && looksLikeExpression(text));
  const exprSource = $derived(exprMode ? stripQueryPrefix(text) : "");
  const compiledExpr = $derived(exprMode ? compileActivityQuery(exprSource) : null);
  const exprError = $derived(compiledExpr && !compiledExpr.ok ? compiledExpr.error : null);

  function handleSearchInput(e: Event) {
    cancelLocate();
    const input = e.currentTarget as HTMLInputElement | HTMLTextAreaElement;
    if (!exprToggle && isExpressionQuery(input.value)) {
      exprToggle = true;
      text = stripQueryPrefix(input.value);
      input.value = text;
    }
  }

  function handleSearchKeydown(e: KeyboardEvent) {
    if (e.key === "Backspace" && exprToggle && text === "") {
      exprToggle = false;
    } else if (expandedSearchOpen && e.key === "Enter" && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      expandedSearchOpen = false;
    }
  }

  function focusActiveSearch() {
    if (expandedSearchOpen) expandedSearchEl?.focus();
    else searchEl?.focus();
  }

  async function openExpandedSearch() {
    expandedSearchOpen = !expandedSearchOpen;
    if (expandedSearchOpen) {
      await tick();
      expandedSearchEl?.focus();
      const len = expandedSearchEl?.value.length ?? 0;
      expandedSearchEl?.setSelectionRange(len, len);
    }
  }

  function onFloatHeaderDown(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest("button")) return;
    const panel = (e.currentTarget as HTMLElement).closest<HTMLElement>(".floating-search");
    if (!panel) return;
    const rect = panel.getBoundingClientRect();
    floatDrag = { startX: e.clientX, startY: e.clientY, origX: rect.left, origY: rect.top };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function onFloatHeaderMove(e: PointerEvent) {
    if (!floatDrag) return;
    const nx = Math.max(8, Math.min(window.innerWidth - 120, floatDrag.origX + (e.clientX - floatDrag.startX)));
    const ny = Math.max(8, Math.min(window.innerHeight - 80, floatDrag.origY + (e.clientY - floatDrag.startY)));
    floatPos = { x: nx, y: ny };
  }

  function onFloatHeaderUp(e: PointerEvent) {
    if (!floatDrag) return;
    floatDrag = null;
    if ((e.currentTarget as HTMLElement).hasPointerCapture(e.pointerId)) {
      (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
    }
  }

  function enableExprMode() {
    cancelLocate();
    exprToggle = true;
    focusActiveSearch();
  }

  function toggleExprMode() {
    cancelLocate();
    if (exprMode) {
      exprToggle = false;
      if (isExpressionQuery(text)) {
        text = stripQueryPrefix(text);
      }
    } else {
      exprToggle = true;
    }
    focusActiveSearch();
  }

  function insertExprSnippet(snippet: string) {
    cancelLocate();
    exprToggle = true;
    const cur = stripQueryPrefix(text).trim();
    text = cur ? `${cur} && ${snippet}` : snippet;
    focusActiveSearch();
  }

  /** Extracts a short snippet around the first matching search term inside `notes_md`. */
  function notesMatchSnippet(notes: string, query: string): string | null {
    if (!notes || exprMode) return null;
    const terms = query
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean);
    if (terms.length === 0) return null;
    const flat = notes.replace(/\s+/g, " ").trim();
    const lower = flat.toLowerCase();
    let bestIdx = -1;
    for (const t of terms) {
      const idx = lower.indexOf(t);
      if (idx !== -1 && (bestIdx === -1 || idx < bestIdx)) bestIdx = idx;
    }
    if (bestIdx === -1) return null;
    const start = Math.max(0, bestIdx - 28);
    const end = Math.min(flat.length, bestIdx + 64);
    return `${start > 0 ? "…" : ""}${flat.slice(start, end)}${end < flat.length ? "…" : ""}`;
  }

  function toggleStream(key: string) {
    cancelLocate();
    selectedStreams = selectedStreams.includes(key)
      ? selectedStreams.filter((k) => k !== key)
      : [...selectedStreams, key];
  }

  function setClauseOp(key: ClauseKey, op: CombineOp) {
    cancelLocate();
    clauseOps = { ...clauseOps, [key]: op };
  }

  function toggleClauseNeg(key: ClauseKey) {
    cancelLocate();
    clauseNeg = { ...clauseNeg, [key]: !clauseNeg[key] };
  }

  const activeClauses = $derived.by((): FilterClause[] => {
    const out: FilterClause[] = [];

    if (period.kind !== "all") {
      const from = periodBounds.from;
      const to = periodBounds.to;
      const periodExpr =
        period.kind === "year"
          ? `season(${JSON.stringify(period.year)})`
          : (() => {
              const sid = period.id;
              return `season(${JSON.stringify(seasons.find((s) => s.id === sid)?.name ?? "")})`;
            })();
      out.push({
        id: "period",
        op: clauseOps.period,
        negate: clauseNeg.period,
        expr: periodExpr,
        test: (ctx) => (!from || ctx.date >= from) && (!to || ctx.date <= to),
      });
    }

    if (sport) {
      const expr = subSport
        ? `(sport == ${JSON.stringify(sport)} && sub_sport == ${JSON.stringify(subSport)})`
        : `sport == ${JSON.stringify(sport)}`;
      out.push({
        id: "sport",
        op: clauseOps.sport,
        negate: clauseNeg.sport,
        expr,
        test: (ctx) => activitySportKey(ctx.activity) === sport && (!subSport || ctx.activity.sub_sport === subSport),
      });
    }

    if (selectedStreams.length > 0) {
      const list = [...selectedStreams];
      const expr =
        list.length === 1
          ? `data(${JSON.stringify(list[0])})`
          : streamMatchMode === "all"
            ? `data(${JSON.stringify(list)})`
            : `${JSON.stringify(list)}.some(s => data.includes(s))`;
      out.push({
        id: "streams",
        op: clauseOps.streams,
        negate: clauseNeg.streams,
        expr,
        test: (ctx) =>
          streamMatchMode === "all"
            ? list.every((k) => ctx.streams.includes(k))
            : list.some((k) => ctx.streams.includes(k)),
      });
    }

    if (selectedSegmentId) {
      const sid = Number(selectedSegmentId);
      const segName = segmentsById.get(sid)?.name ?? String(sid);
      out.push({
        id: "segment",
        op: clauseOps.segment,
        negate: clauseNeg.segment,
        expr: `segment(${JSON.stringify(segName)})`,
        test: (ctx) => ctx.segmentIds.includes(sid),
      });
    }

    if (selectedRouteId) {
      const rid = Number(selectedRouteId);
      const routeName = segmentsById.get(rid)?.name ?? String(rid);
      out.push({
        id: "route",
        op: clauseOps.route,
        negate: clauseNeg.route,
        expr: `route(${JSON.stringify(routeName)})`,
        test: (ctx) => ctx.segmentIds.includes(rid),
      });
    }

    const gear = gearFilter ? equipmentFilter(gearFilter, equipment.all) : null;
    if (gear) {
      out.push({ id: "equipment", op: clauseOps.equipment, negate: clauseNeg.equipment, ...gear });
    }

    if (code) {
      const target = code;
      out.push({
        id: "workout",
        op: clauseOps.workout,
        negate: clauseNeg.workout,
        expr: `workout(${JSON.stringify(target)})`,
        test: (ctx) => (ctx.activity.workout_code ?? "").toLowerCase() === target.toLowerCase(),
      });
    }

    if (rpe) {
      const target = Number(rpe);
      out.push({
        id: "rpe",
        op: clauseOps.rpe,
        negate: clauseNeg.rpe,
        expr: `rpe(${target})`,
        test: (ctx) => ctx.activity.rpe !== null && Math.round(ctx.activity.rpe) === target,
      });
    }

    if (zone) {
      const target = Number(zone);
      out.push({
        id: "zone",
        op: clauseOps.zone,
        negate: clauseNeg.zone,
        expr: `zone(${target})`,
        test: (ctx) => ctx.activity.workout_zone === target,
      });
    }

    if (testsOnly) {
      out.push({
        id: "tests",
        op: clauseOps.tests,
        negate: clauseNeg.tests,
        expr: "is_test",
        test: (ctx) => ctx.activity.is_test,
      });
    }

    return out;
  });

  const drawerFilterCount = $derived(activeClauses.length + (jumpDate ? 1 : 0));

  const needsClientEval = $derived(
    exprMode ||
      ownSportsShareFilter ||
      selectedStreams.length > 0 ||
      Boolean(selectedSegmentId) ||
      Boolean(selectedRouteId) ||
      Boolean(gearFilter) ||
      activeClauses.some((c, i) => c.negate || (i > 0 && c.op !== "and")),
  );

  const filtered = $derived(
    Boolean(text.trim() || drawerFilterCount > 0 || unconfirmedOnly || pendingMergesOnly || $routeCandidatesOnly),
  );

  let activities = $state<Activity[]>([]);
  let error = $state<string | null>(null);
  let extraLimit = $state(0);
  const effectiveLimit = $derived<number | null>(
    $activityListLimit === null ? null : $activityListLimit + extraLimit,
  );
  let listEl: HTMLUListElement | undefined = $state();
  let lastScrolledId: number | null = null;
  let locatingId: number | null = null;
  let trackedSelectedId: number | null = null;
  let pendingLocateId: number | null = null;
  let pendingLocateKeepFilters = false;
  let loadedOnce = false;
  let loadSeq = 0;
  let jumpSeq = 0;

  function cancelLocate() {
    pendingLocateId = null;
    pendingLocateKeepFilters = false;
    locatingId = null;
    jumpSeq += 1;
  }

  function mergeYears(years: Iterable<string>) {
    const set = new Set(availableYears);
    let added = false;
    for (const y of years) {
      if (y && !set.has(y)) {
        set.add(y);
        added = true;
      }
    }
    if (added) {
      availableYears = [...set].sort((a, b) => b.localeCompare(a));
    }
  }

  async function refreshYears() {
    if (!inTauri()) return;
    try {
      const [res] = await api.resolveRequests([
        {
          schema: 1,
          id: "activity-years",
          request: {
            kind: "metric-series",
            metric: "duration",
            aggregation: "month",
            stat: "sum",
            sports: [],
            from: null,
            to: null,
          },
        },
      ]);
      if (res?.result.kind === "metric-series") {
        const yrs = [...new Set(res.result.points.map((p) => p.date.slice(0, 4)))].sort((a, b) =>
          b.localeCompare(a),
        );
        if (yrs.length > 0) availableYears = yrs;
      }
    } catch {
      // Fall back to years seen in loaded activities.
    }
  }

  async function refreshSeasons() {
    try {
      const list = await api.seasonsList();
      seasons = list;
      const activeSeasonId = period.kind === "season" ? period.id : null;
      if (activeSeasonId !== null && !list.some((s) => s.id === activeSeasonId)) {
        period = { kind: "all" };
      }
    } catch {
      // Leave seasons empty when unavailable.
    }
  }

  async function refreshUnconfirmed() {
    try {
      const ids = await api.segmentsUnconfirmedActivities();
      unconfirmedActivityIds = new Set(ids);
      if (ids.length === 0 && unconfirmedOnly) unconfirmedOnly = false;
    } catch {
      unconfirmedActivityIds = new Set();
    }
  }

  async function refreshFilterMetadata() {
    try {
      usedWorkoutCodes = await api.workoutCodes();
    } catch {
      usedWorkoutCodes = [];
    }
    try {
      allSegments = await api.segmentsList();
    } catch {
      allSegments = [];
    }
    try {
      searchIndex = await api.activitySearchIndex();
    } catch {
      searchIndex = [];
    }
  }

  function selectPeriod(next: PeriodValue) {
    cancelLocate();
    period = next;
    jumpDate = "";
    jumpAnchorDate = "";
    extraLimit = 0;
  }

  function copyFiltersAsQuery() {
    const generated = clausesToExpression(activeClauses);
    if (!generated) return;
    clearDrawerOnly();
    exprToggle = true;
    text = stripQueryPrefix(generated);
    filtersOpen = false;
    searchEl?.focus();
  }

  function clearDrawerOnly() {
    kind = "";
    rpe = "";
    zone = "";
    code = "";
    testsOnly = false;
    selectedStreams = [];
    streamMatchMode = "all";
    selectedSegmentId = "";
    selectedRouteId = "";
    gearFilter = "";
    clauseOps = { ...DEFAULT_OPS };
    clauseNeg = { ...DEFAULT_NEG };
    period = { kind: "all" };
    jumpDate = "";
    jumpAnchorDate = "";
    extraLimit = 0;
  }

  function clearFilters() {
    cancelLocate();
    exprToggle = false;
    text = "";
    unconfirmedOnly = false;
    pendingMergesOnly = false;
    routeCandidatesOnly.set(false);
    clearDrawerOnly();
  }

  async function scrollToSelected(id: number) {
    await tick();
    const row = listEl?.querySelector<HTMLElement>(`li[data-activity-id="${id}"]`);
    if (row) {
      row.scrollIntoView({ block: "center", behavior: "smooth" });
      lastScrolledId = id;
    }
  }

  /** Whether the list shows the activity, or for a group's combined activity, one of its parts. */
  function isListed(id: number): boolean {
    const g = $groups.byCombined.get(id);
    const ids = g ? g.group.members.flatMap((m) => (m.activity_id === null ? [] : [m.activity_id])) : [id];
    return activities.some((a) => ids.includes(a.id));
  }

  async function ensureSelectedVisible(targetId: number) {
    if (pendingLocateId !== targetId) return;
    if (isListed(targetId)) {
      pendingLocateId = null;
      pendingLocateKeepFilters = false;
      if (lastScrolledId !== targetId) await scrollToSelected(targetId);
      return;
    }
    if (locatingId === targetId) return;
    locatingId = targetId;
    try {
      const detail = await api.getActivity(targetId);
      if (pendingLocateId !== targetId) return;
      const d = activityDate(detail.activity.start_utc, detail.activity.tz_offset_s);
      const targetYear = d.slice(0, 4);
      mergeYears([targetYear]);
      let changed = false;
      if (
        !pendingLocateKeepFilters &&
        (text ||
          kind ||
          rpe ||
          zone ||
          code ||
          testsOnly ||
          selectedStreams.length > 0 ||
          selectedSegmentId ||
          selectedRouteId ||
          gearFilter ||
          unconfirmedOnly ||
          pendingMergesOnly ||
          $routeCandidatesOnly)
      ) {
        text = "";
        unconfirmedOnly = false;
        pendingMergesOnly = false;
        routeCandidatesOnly.set(false);
        kind = "";
        rpe = "";
        zone = "";
        code = "";
        testsOnly = false;
        selectedStreams = [];
        selectedSegmentId = "";
        selectedRouteId = "";
        gearFilter = "";
        clauseOps = { ...DEFAULT_OPS };
        clauseNeg = { ...DEFAULT_NEG };
        changed = true;
      }
      const alreadyOnTargetYear = period.kind === "year" && period.year === targetYear;
      if (effectiveLimit !== null && (!alreadyOnTargetYear || jumpAnchorDate !== "")) {
        period = { kind: "year", year: targetYear };
        jumpDate = "";
        jumpAnchorDate = "";
        extraLimit = 0;
        changed = true;
      } else if (period.kind !== "all" && !alreadyOnTargetYear) {
        period = { kind: "year", year: targetYear };
        jumpDate = "";
        jumpAnchorDate = "";
        extraLimit = 0;
        changed = true;
      } else if (effectiveLimit !== null && extraLimit < 2000 && activities.length >= effectiveLimit) {
        extraLimit = 2000;
        changed = true;
      }
      if (!changed && pendingLocateId === targetId) {
        pendingLocateId = null;
        pendingLocateKeepFilters = false;
      }
    } catch {
      if (pendingLocateId === targetId) {
        pendingLocateId = null;
        pendingLocateKeepFilters = false;
      }
    } finally {
      if (locatingId === targetId) locatingId = null;
    }
  }

  /** Matches as the backend's plain-text `ActivityFilter.text` does. */
  function plainTextMatches(a: Activity, raw: string, groupName: string | null): boolean {
    const terms = raw
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean);
    if (terms.length === 0) return true;
    const fields = [
      a.name,
      a.notes_md,
      a.workout_code ?? "",
      a.sub_sport ?? "",
      groupName ?? "",
      ...(a.keywords ?? []),
      ...a.places,
    ].map((f) => f.toLowerCase());
    return terms.every((t) => fields.some((f) => f.includes(t)));
  }

  /** Which activities to list: active ones, those hidden for a merge, or both. */
  const stageFlags = $derived({ with_hidden: $activityStages.hidden, without_active: !$activityStages.active });
  const showingStages = $derived($activityStages.hidden || !$activityStages.active);

  async function load() {
    const seq = ++loadSeq;
    try {
      let rows: Activity[];

      if (needsClientEval) {
        if (compiledExpr && !compiledExpr.ok) {
          // Keep current list while user finishes typing an incomplete expression.
          return;
        }
        const all = await api.listActivities({
          text: null,
          sports: [],
          sub_sports: [],
          rpes: [],
          workout_zones: [],
          workout_code: null,
          from: null,
          to: null,
          limit: null,
          offset: null,
          tests_only: false,
          unconfirmed_segments_only: unconfirmedOnly,
          ...stageFlags,
        });
        if (seq !== loadSeq) return;
        const only = onlyIds;
        const exprTest = compiledExpr?.ok ? compiledExpr.query.test : null;
        const clauses = activeClauses;
        const idxMap = searchIndexById;
        const segMap = segmentsById;
        const sList = seasons;
        const gearMap = equipmentById;
        const groupIdx = $groups;

        const matched = all.filter((a) => {
          if (only && !only.has(a.id)) return false;
          const groupName = groupIdx.byMember.get(a.id)?.group.name ?? null;
          if (!exprMode && text.trim() && !plainTextMatches(a, text, groupName)) return false;
          const meta = idxMap.get(a.id);
          const ctx = buildActivityQueryContext(
            a,
            meta?.streams ?? [],
            meta?.segment_ids ?? [],
            segMap,
            sList,
            gearMap,
          );
          if (exprTest && !exprTest(ctx)) return false;
          if (clauses.length > 0 && !evaluateFilterClauses(clauses, ctx)) return false;
          return true;
        });
        rows = effectiveLimit !== null ? matched.slice(0, effectiveLimit) : matched;
      } else {
        const base = {
          text: text.trim() || null,
          sports: serverSports,
          sub_sports: subSport ? [subSport] : [],
          rpes: rpe ? [Number(rpe)] : [],
          workout_zones: zone ? [Number(zone)] : [],
          workout_code: code.trim() || null,
          offset: null,
          tests_only: testsOnly,
          unconfirmed_segments_only: unconfirmedOnly,
          ...stageFlags,
        };
        const only = onlyIds;
        if (only) {
          const all = await api.listActivities({
            ...base,
            from: periodBounds.from,
            to: periodBounds.to,
            limit: null,
          });
          if (seq !== loadSeq) return;
          rows = all.filter((a) => only.has(a.id));
        } else if (period.kind === "all" && jumpAnchorDate && effectiveLimit !== null) {
          const afterCap = Math.floor(effectiveLimit / 2);
          const afterAll =
            afterCap > 0
              ? await api.listActivities({
                  ...base,
                  from: addDays(jumpAnchorDate, 1),
                  to: null,
                  limit: null,
                })
              : [];
          if (seq !== loadSeq) return;
          const newer = afterCap > 0 ? afterAll.slice(-afterCap) : [];
          const beforeLimit = Math.max(1, effectiveLimit - newer.length);
          const older = await api.listActivities({
            ...base,
            from: null,
            to: jumpAnchorDate,
            limit: beforeLimit,
          });
          if (seq !== loadSeq) return;
          const extraNewer = effectiveLimit - newer.length - older.length;
          const finalNewer = extraNewer > 0 ? afterAll.slice(-(newer.length + extraNewer)) : newer;
          rows = [...finalNewer, ...older];
        } else {
          rows = await api.listActivities({
            ...base,
            from: periodBounds.from,
            to: periodBounds.to,
            limit: effectiveLimit,
          });
          if (seq !== loadSeq) return;
        }
      }

      loadedOnce = true;
      activities = rows;
      error = null;
      if (rows.length > 0) {
        mergeYears(rows.map((a) => activityDate(a.start_utc, a.tz_offset_s).slice(0, 4)));
      }
      const sel = $selectedActivity;
      if (sel === null && rows.length > 0) {
        trackedSelectedId = rows[0].id;
        pendingLocateId = null;
        pendingLocateKeepFilters = false;
        lastScrolledId = rows[0].id;
        selectedActivity.set(rows[0].id);
      } else if (sel !== null && isListed(sel)) {
        if (pendingLocateId === sel) {
          pendingLocateId = null;
          pendingLocateKeepFilters = false;
        }
        if (lastScrolledId !== sel) await scrollToSelected(sel);
      } else if (sel !== null && pendingLocateId === sel) {
        void ensureSelectedVisible(sel);
      }
    } catch (e) {
      if (seq === loadSeq) error = errorMessage(e);
    }
  }

  async function jumpToSelectedDate() {
    if (!jumpDate) {
      cancelLocate();
      jumpAnchorDate = "";
      extraLimit = 0;
      return;
    }
    const seq = ++jumpSeq;
    try {
      const before = await api.listActivities({
        text: exprMode ? null : text.trim() || null,
        sports: serverSports,
        sub_sports: subSport ? [subSport] : [],
        rpes: rpe ? [Number(rpe)] : [],
        workout_zones: zone ? [Number(zone)] : [],
        workout_code: code.trim() || null,
        from: null,
        to: jumpDate,
        limit: 1,
        offset: null,
        tests_only: testsOnly,
        unconfirmed_segments_only: unconfirmedOnly,
        ...stageFlags,
      });
      if (seq !== jumpSeq) return;
      let target = before[0];
      if (!target) {
        const after = await api.listActivities({
          text: exprMode ? null : text.trim() || null,
          sports: serverSports,
          sub_sports: subSport ? [subSport] : [],
          rpes: rpe ? [Number(rpe)] : [],
          workout_zones: zone ? [Number(zone)] : [],
          workout_code: code.trim() || null,
          from: jumpDate,
          to: null,
          limit: null,
          offset: null,
          tests_only: testsOnly,
          unconfirmed_segments_only: unconfirmedOnly,
          ...stageFlags,
        });
        if (seq !== jumpSeq) return;
        target = after[after.length - 1];
      }
      const prevWasAll = period.kind === "all";
      const prevAnchor = jumpAnchorDate;
      const prevExtraLimit = extraLimit;
      const nextAnchor = target ? activityDate(target.start_utc, target.tz_offset_s) : "";
      period = { kind: "all" };
      jumpAnchorDate = nextAnchor;
      extraLimit = 0;
      if (target) {
        trackedSelectedId = target.id;
        lastScrolledId = null;
        selectedActivity.set(target.id);
        const windowUnchanged = prevWasAll && prevAnchor === nextAnchor && prevExtraLimit === 0;
        if (windowUnchanged && activities.some((a) => a.id === target.id)) {
          pendingLocateId = null;
          pendingLocateKeepFilters = false;
          await scrollToSelected(target.id);
        } else {
          pendingLocateId = target.id;
          pendingLocateKeepFilters = true;
          if (windowUnchanged && loadedOnce) {
            await ensureSelectedVisible(target.id);
          }
        }
      }
    } catch (e) {
      if (seq === jumpSeq) error = errorMessage(e);
    }
  }

  $effect(() => {
    void $dataVersion;
    void refreshYears();
    void refreshSeasons();
    void refreshUnconfirmed();
    void refreshFilterMetadata();
  });

  $effect(() => {
    if ($pendingMergesByActivity.size === 0 && pendingMergesOnly) {
      pendingMergesOnly = false;
    }
  });

  $effect(() => {
    void [
      text,
      exprToggle,
      kind,
      periodBounds.from,
      periodBounds.to,
      period.kind,
      jumpAnchorDate,
      rpe,
      zone,
      code,
      testsOnly,
      selectedStreams,
      streamMatchMode,
      selectedSegmentId,
      selectedRouteId,
      gearFilter,
      equipmentById,
      clauseOps,
      clauseNeg,
      searchIndex,
      allSegments,
      seasons,
      unconfirmedOnly,
      pendingMergesOnly,
      $pendingMergesByActivity,
      onlyIds,
      effectiveLimit,
      $dataVersion,
      stageFlags,
    ];
    void load();
  });

  $effect(() => {
    const sel = $selectedActivity;
    if (sel === null) {
      trackedSelectedId = null;
      pendingLocateId = null;
      pendingLocateKeepFilters = false;
      return;
    }
    if (sel === trackedSelectedId) return;
    trackedSelectedId = sel;
    pendingLocateId = sel;
    pendingLocateKeepFilters = false;
    untrack(() => {
      if (!loadedOnce) return;
      if (isListed(sel)) {
        pendingLocateId = null;
        if (lastScrolledId !== sel) void scrollToSelected(sel);
      } else {
        void ensureSelectedVisible(sel);
      }
    });
  });

  /** The list with each group folded into one row in place of its parts. */
  const listRows = $derived(foldGroups(activities, $groups));
  /** The group the selected activity is in, or is the combined activity of; its parts show. */
  const openGroup = $derived(groupOf($groups, $selectedActivity));

  /** Selects the row `by` places down the list; false at either end. */
  function step(by: number): boolean {
    const ids = visibleIds(listRows, openGroup);
    const next = ids[ids.indexOf($selectedActivity ?? -1) + by];
    if (next !== undefined) select(next);
    return next !== undefined;
  }

  function select(id: number) {
    trackedSelectedId = id;
    pendingLocateId = null;
    pendingLocateKeepFilters = false;
    lastScrolledId = id;
    selectedActivity.set(id);
    void scrollToSelected(id);
  }

  /** Where a Shift-click's run of rows starts. */
  let anchor: number | null = null;
  const pickedSet = $derived(new Set($pickedActivities));
  /** The activities a list action applies to: those picked, else the selected one. */
  const chosen = $derived(
    $pickedActivities.length > 0 ? $pickedActivities : $selectedActivity !== null ? [$selectedActivity] : [],
  );

  /** Selects a row; with Cmd/Ctrl picks it too, with Shift the rows from the last click. */
  function clickRow(e: MouseEvent, id: number) {
    const toggle = e.metaKey || e.ctrlKey;
    const range = e.shiftKey;
    const next = pickAfterClick($pickedActivities, visibleIds(listRows, openGroup), id, {
      toggle,
      range,
      anchor,
      selected: $selectedActivity,
    });
    // One pick is just the selection.
    pickedActivities.set(next.length > 1 ? next : []);
    if (!range) anchor = id;
    const shown = next.includes(id) || next.length === 0 ? id : next[next.length - 1];
    if (shown !== $selectedActivity) select(shown);
  }

  /**
   * Keeps a Shift- or Cmd-click from selecting the rows' text; the list
   * still takes the focus, for the arrow keys.
   */
  function pressRow(e: MouseEvent) {
    if (!(e.shiftKey || e.metaKey || e.ctrlKey)) return;
    e.preventDefault();
    listEl?.focus({ preventScroll: true });
  }

  let menu = $state<{ x: number; y: number } | null>(null);
  const plan = $derived(planGrouping(chosen, $groups));
  const groupLabel = $derived.by(() => {
    if ("error" in plan) return "Group activities…";
    if (plan.existing && plan.add.length > 0) return `Add to “${plan.existing.group.name}”…`;
    if (plan.existing) return "Edit group…";
    return chosen.length > 1 ? `Group ${chosen.length} activities…` : "Group with…";
  });

  /** Opens the row's menu, picking the row unless it is among those picked. */
  function openMenu(e: MouseEvent, id: number) {
    e.preventDefault();
    if (!chosen.includes(id)) {
      pickedActivities.set([]);
      anchor = id;
      select(id);
    }
    menu = { x: e.clientX, y: e.clientY };
  }

  function menuAction(id: string) {
    menu = null;
    runAction(id);
  }

  /** The listed activities among those chosen; a group's own row is not one. */
  const editable = $derived(activities.filter((a) => chosen.includes(a.id)));
  /** Those that can be deleted: not hidden for a merge, which only undoing it brings back. */
  const deletable = $derived(editable.filter((a) => !a.hidden));
  /** The activities the bulk editor is open on. */
  let bulkEditing = $state<Activity[] | null>(null);

  function editChosen() {
    menu = null;
    if (editable.length > 0) bulkEditing = editable;
  }

  /**
   * Reads the chosen activities again from their original files after
   * asking, replacing their streams, laps and totals; what the user gave
   * them stays. A merged activity keeping its parts is built again.
   */
  async function rereadChosen() {
    menu = null;
    const chosenNow = editable;
    if (chosenNow.length === 0) return;
    const what = chosenNow.length === 1 ? `“${chosenNow[0].name}”` : `${chosenNow.length} activities`;
    const question =
      `Read ${what} again from the original files? Streams, laps and totals are replaced with what Harrier reads now; ` +
      "titles, sports, RPE, notes and other details you set stay.";
    if (!(await askConfirm(question, { action: "Re-read" }))) return;
    try {
      await api.activitiesReread(chosenNow.map((a) => a.id));
      notify(`Re-reading ${what}…`);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  /** Deletes the chosen activities (not a group's own row) after asking. */
  async function deleteChosen() {
    menu = null;
    const doomed = deletable;
    if (doomed.length === 0) return;
    const question = deleteQuestion(
      doomed.map((a) => a.name),
      { one: "activity", many: "activities" },
      { one: "Its original file is kept, so it can be imported again.", many: "Their original files are kept, so they can be imported again." },
    );
    if (!(await askConfirm(question, { action: "Delete", danger: true }))) return;
    const rows = visibleIds(listRows, openGroup);
    const out = await deleteEach(doomed.map((a) => a.id), (id) => api.deleteActivity(id), errorMessage);
    const next = nextAfterRemoving(rows, out.deleted, $selectedActivity);
    pickedActivities.set([]);
    if (next !== $selectedActivity) {
      if (next === null) selectedActivity.set(null);
      else select(next);
    }
    if (out.error) error = out.failed === doomed.length ? out.error : `${out.failed} of ${doomed.length} not deleted: ${out.error}`;
    else if (out.deleted.length > 1) notify(`Deleted ${out.deleted.length} activities.`);
    bumpData();
  }

  function keydown(e: KeyboardEvent) {
    if ((e.key === "ArrowDown" && step(1)) || (e.key === "ArrowUp" && step(-1))) e.preventDefault();
  }

  let searchEl: HTMLInputElement | undefined = $state();

  onMount(() => {
    if (inTauri()) {
      void api.settingsGet("activity_list_limit").then((v) => {
        if (v === "all") activityListLimit.set(null);
        else if (typeof v === "number" && v > 0) activityListLimit.set(Math.round(v));
      });
      void api.settingsGet("activity_list_equipment").then((v) => {
        if (typeof v === "boolean") showEquipmentInList.set(v);
      });
    }
    return onActions({
      "activity-next": () => step(1),
      "activity-previous": () => step(-1),
      "activity-find": () => {
        searchEl?.focus();
        searchEl?.select();
      },
      "activity-filters-clear": clearFilters,
      "activity-discover-routes": discoverRoutesInList,
      "activity-edit-picked": editChosen,
    });
  });
</script>

<!-- Whether active activities, those hidden for a merge, or both are listed. -->
{#snippet stageToggles()}
  <span class="stage-toggles">
    <label class="muted" title="Activities in the library">
      <input
        type="checkbox"
        checked={$activityStages.active}
        onchange={(e) => {
          cancelLocate();
          activityStages.update((s) => ({ ...s, active: (e.target as HTMLInputElement).checked }));
        }}
      /> Active
    </label>
    <label class="muted" title="Activities merged into another, kept hidden so the merge can be undone">
      <input
        type="checkbox"
        checked={$activityStages.hidden}
        onchange={(e) => {
          cancelLocate();
          activityStages.update((s) => ({ ...s, hidden: (e.target as HTMLInputElement).checked }));
        }}
      /> Hidden
    </label>
  </span>
{/snippet}

{#snippet clauseControl(key: ClauseKey, active: boolean)}
  {#if active}
    <span class="clause-ctl">
      <select
        class="op-select"
        aria-label={`Combine operator for ${key}`}
        value={clauseOps[key]}
        onchange={(e) => setClauseOp(key, (e.target as HTMLSelectElement).value as CombineOp)}
        title="How this filter combines with previous filters"
      >
        <option value="and">AND</option>
        <option value="or">OR</option>
        <option value="xor">XOR</option>
      </select>
      <button
        type="button"
        class="neg-btn"
        class:active={clauseNeg[key]}
        onclick={() => toggleClauseNeg(key)}
        title={clauseNeg[key] ? "Negated (NOT) — click to match normally" : "Negate this filter (NOT)"}
      >!</button>
    </span>
  {/if}
{/snippet}

<div class="list">
  <div class="filters">
    <div class="row search-row">
      <div class="search-wrap grow" class:expr-active={exprMode} class:expr-err={Boolean(exprError)}>
        <button
          type="button"
          class="expr-toggle"
          class:active={exprMode}
          onclick={toggleExprMode}
          aria-pressed={exprMode}
          title={exprMode
            ? "Expression filter mode active (click to return to plain text search)"
            : "Switch to expression filter mode (or prefix search with >)"}
        >&gt;</button>
        <input
          class="search-input"
          type="search"
          placeholder={exprMode ? 'data(["power", "hr"]) && exists("rpe")' : "Search name, notes, workout… (or >)"}
          title="Plain text searches name, notes, workout code, sub-sport, keywords, places & group names; click > or type > to switch to expression mode"
          bind:value={text}
          oninput={handleSearchInput}
          onkeydown={handleSearchKeydown}
          bind:this={searchEl}
        />
        <button
          type="button"
          class="expand-btn"
          class:active={expandedSearchOpen}
          onclick={openExpandedSearch}
          title="Open floating expandable search & expression editor"
          aria-label="Expand search bar"
          aria-expanded={expandedSearchOpen}
        >⤢</button>
      </div>
      <button
        type="button"
        class="mini"
        class:active-btn={helpOpen}
        onclick={() => (helpOpen = !helpOpen)}
        title="Show all expression fields, data streams, and syntax reference"
        aria-label="Expression syntax help"
      >?</button>
      <button
        type="button"
        class="mini"
        class:active-btn={filtersOpen || drawerFilterCount > 0}
        onclick={() => (filtersOpen = !filtersOpen)}
        aria-expanded={filtersOpen}
        title="Show or hide activity filter dropdowns"
      >
        Filters{drawerFilterCount > 0 ? ` (${drawerFilterCount})` : ""}
      </button>
      {#if filtered}
        <button type="button" class="mini" onclick={clearFilters} title="Clear the search and filters">Clear</button>
      {/if}
    </div>

    {#if exprError}
      <p class="error expr-error">{exprError}</p>
    {:else if exprHint}
      <div class="row expr-hint">
        <span class="grow">Searching plain text.</span>
        <button type="button" class="mini expr-hint-btn" onclick={enableExprMode}>Run as &gt; expression</button>
      </div>
    {/if}

    {#if helpOpen}
      <div class="help-box">
        <div class="row">
          <strong class="grow">Expression reference (click <code>&gt;</code> or prefix with <code>&gt;</code>)</strong>
          <button type="button" class="mini" onclick={() => (helpOpen = false)}>✕</button>
        </div>
        <p class="muted help-desc">
          <strong>Operators:</strong> <code>&amp;&amp;</code>/<code>and</code>, <code>||</code>/<code>or</code>, <code>^</code>/<code>xor</code>, <code>!</code>/<code>not</code>, <code>in</code>, <code>not in</code>, <code>~=</code>, <code>/regex/i</code>.<br />
          <strong>Existence vs values:</strong> use fields directly for values (<code>rpe &gt;= 8</code>), or <code>exists(["rpe", "workout_code"])</code> / <code>rpe.exists</code> / <code>["rpe", "workout_code"].map(s =&gt; s.exists)</code>.<br />
          <strong>List methods:</strong> <code>.includes()</code>, <code>.some()</code>, <code>.every()</code>, <code>.map()</code>, <code>.filter()</code>, <code>.length</code> · <strong>Units:</strong> <code>s</code>, <code>min</code>, <code>h</code>, <code>km</code>, <code>mi</code>.
        </p>

        <div class="ref-group">
          <div class="ref-title">Recorded streams — <code>data(...)</code> / <code>data</code></div>
          <div class="ref-chips">
            {#each QUERY_STREAM_DOCS as item (item.name)}
              <button
                type="button"
                class="ref-chip"
                onclick={() => insertExprSnippet(item.insert)}
                title={`${item.detail}${item.aliases?.length ? ` (aliases: ${item.aliases.join(", ")})` : ""} — click to insert`}
              ><code>{item.name}</code></button>
            {/each}
            {#each extraStreamKeys as extra (extra)}
              <button
                type="button"
                class="ref-chip extra"
                onclick={() => insertExprSnippet(`data(${JSON.stringify(extra)})`)}
                title={`Custom stream field in your library — click to insert`}
              ><code>{extra}</code></button>
            {/each}
          </div>
        </div>

        <div class="ref-group">
          <div class="ref-title">Activity fields — values &amp; <code>exists(...)</code> / <code>.exists</code></div>
          <div class="ref-grid">
            {#each QUERY_FIELD_DOCS as item (item.name)}
              <button
                type="button"
                class="ref-item"
                onclick={() => insertExprSnippet(item.insert)}
                title={`${item.detail}${item.aliases?.length ? ` (aliases: ${item.aliases.join(", ")})` : ""} — click to insert ${item.insert}`}
              >
                <code>{item.name}</code>
                <span class="ref-kind">{item.kind}</span>
              </button>
            {/each}
          </div>
        </div>

        <div class="ref-group">
          <div class="ref-title">Collections &amp; helpers</div>
          <div class="ref-chips">
            {#each QUERY_COLLECTION_DOCS as item (item.name)}
              {@const count =
                item.name === "segments"
                  ? partialSegments.length
                  : item.name === "routes"
                    ? routeSegments.length
                    : item.name === "seasons"
                      ? seasons.length
                      : null}
              <button
                type="button"
                class="ref-chip"
                onclick={() => insertExprSnippet(item.insert)}
                title={`${item.detail} — click to insert ${item.insert}`}
              ><code>{item.name}</code>{#if count !== null}<span class="ref-count">{count}</span>{/if}</button>
            {/each}
          </div>
        </div>

        <div class="examples">
          {#each EXPR_EXAMPLES as ex (ex.label)}
            <button
              type="button"
              class="example-btn"
              onclick={() => {
                cancelLocate();
                exprToggle = true;
                text = ex.query;
                helpOpen = false;
                searchEl?.focus();
              }}
              title={ex.query}
            >
              <span>{ex.label}</span>
              <code>&gt; {ex.query}</code>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#if filtersOpen}
      <div class="filter-drawer">
        <div class="filter-row">
          <PeriodPicker value={period} years={availableYears} {seasons} onselect={selectPeriod} />
          {@render clauseControl("period", period.kind !== "all")}
          <input
            type="date"
            class="jump-date"
            bind:value={jumpDate}
            onchange={jumpToSelectedDate}
            title="Jump to nearest activity on or before this date"
            aria-label="Jump to date"
          />
        </div>

        <div class="filter-row">
          <select class="grow" bind:value={kind} onchange={cancelLocate} title="Sport">
            <option value="">All sports</option>
            <!-- Hidden sports too, as their activities stay. -->
            {#each sports.all as d (d.key)}
              {#if d.sub_sports.length}
                <optgroup label={d.label}>
                  <option value={d.key}>All {d.label.toLowerCase()}</option>
                  {#each d.sub_sports as sub (sub)}
                    <option value={`${d.key}/${sub}`}>{subSportLabel(sub)}</option>
                  {/each}
                </optgroup>
              {:else}
                <option value={d.key}>{d.label}</option>
              {/if}
            {/each}
          </select>
          {@render clauseControl("sport", Boolean(sport))}
        </div>

        <div class="filter-block">
          <div class="row stream-head">
            <span class="muted">Data streams</span>
            {#if selectedStreams.length > 1}
              <select
                class="op-select"
                aria-label="Data stream match mode"
                bind:value={streamMatchMode}
                onchange={cancelLocate}
              >
                <option value="all">All</option>
                <option value="any">Any</option>
              </select>
            {/if}
            <span class="grow"></span>
            {@render clauseControl("streams", selectedStreams.length > 0)}
          </div>
          <div class="stream-chips">
            {#each STREAM_OPTIONS as opt (opt.key)}
              <button
                type="button"
                class="chip-btn"
                class:active={selectedStreams.includes(opt.key)}
                onclick={() => toggleStream(opt.key)}
              >{opt.label}</button>
            {/each}
          </div>
        </div>

        <div class="filter-row">
          <select class="grow" bind:value={selectedSegmentId} onchange={cancelLocate} aria-label="Filter by segment" title="Segment">
            <option value="">Any segment</option>
            {#each partialSegments as s (s.id)}
              <option value={String(s.id)}>{s.name}</option>
            {/each}
          </select>
          {@render clauseControl("segment", Boolean(selectedSegmentId))}
        </div>

        <div class="filter-row">
          <select class="grow" bind:value={selectedRouteId} onchange={cancelLocate} aria-label="Filter by route" title="Route">
            <option value="">Any route</option>
            {#each routeSegments as r (r.id)}
              <option value={String(r.id)}>{r.name}</option>
            {/each}
          </select>
          {@render clauseControl("route", Boolean(selectedRouteId))}
          <button
            type="button"
            class="mini"
            disabled={discovering}
            onclick={discoverRoutesInList}
            title="Scan GPS activities not yet on a route and list only those that could become one"
          >{discovering ? "Scanning…" : "Discover routes"}</button>
        </div>

        {#if gearChoices.length > 0}
          <div class="filter-row">
            <select class="grow" bind:value={gearFilter} onchange={cancelLocate} aria-label="Filter by equipment" title="Equipment">
              <option value="">Any equipment</option>
              {#each gearChoices as choice (choice.sport)}
                <optgroup label={sportDef(choice.sport)?.label ?? choice.sport}>
                  {#each choice.categories as category (category)}
                    <option value={missingFilter(choice.sport, category)}>No {category}</option>
                  {/each}
                  {#each choice.items as item (item.id)}
                    <option value={itemFilter(item)}>{item.name} ({item.category})</option>
                  {/each}
                </optgroup>
              {/each}
              <option value={OTHER_SPORT_FILTER}>Equipment of another sport</option>
            </select>
            {@render clauseControl("equipment", Boolean(gearFilter))}
          </div>
        {/if}

        <div class="filter-row">
          <select class="grow" bind:value={code} onchange={cancelLocate} aria-label="Filter by workout code" title="Used workout codes">
            <option value="">Any workout code</option>
            {#each usedWorkoutCodes as wc (wc)}
              <option value={wc}>{wc}</option>
            {/each}
          </select>
          {@render clauseControl("workout", Boolean(code))}
        </div>

        <div class="filter-row">
          <select class="grow" bind:value={rpe} onchange={cancelLocate} title="RPE">
            <option value="">Any RPE</option>
            {#each Array.from({ length: 10 }, (_, i) => i + 1) as r (r)}<option value={String(r)}>RPE {r}</option>{/each}
          </select>
          {@render clauseControl("rpe", Boolean(rpe))}
        </div>

        <div class="filter-row">
          <select class="grow" bind:value={zone} onchange={cancelLocate} title="Workout zone">
            <option value="">Any zone</option>
            {#each WORKOUT_ZONES as z (z.zone)}<option value={String(z.zone)}>{z.label}</option>{/each}
          </select>
          {@render clauseControl("zone", Boolean(zone))}
        </div>

        <div class="filter-row">
          <label class="muted grow" title="Only activities marked as tests">
            <input type="checkbox" bind:checked={testsOnly} onchange={cancelLocate} /> Tests only
          </label>
          {@render clauseControl("tests", testsOnly)}
        </div>

        <div class="filter-row">
          {@render stageToggles()}
        </div>

        {#if activeClauses.length > 0}
          <div class="row drawer-foot">
            <button
              type="button"
              class="mini grow"
              onclick={copyFiltersAsQuery}
              title="Move these dropdown filters into the search bar as an editable > expression"
            >Copy as &gt; query</button>
            <button type="button" class="mini" onclick={clearFilters}>Reset all</button>
          </div>
        {/if}
      </div>
    {/if}

    {#if pendingMergeCount > 0 || pendingMergesOnly}
      <div class="row pending-merge-bar">
        <button
          type="button"
          class="grow pending-merge-filter"
          class:active={pendingMergesOnly}
          onclick={() => {
            cancelLocate();
            pendingMergesOnly = !pendingMergesOnly;
          }}
          title="Filter activities to those with an import merge waiting for review"
        >
          {pendingMergesOnly ? `Showing merge reviews (${pendingMergeCount})` : `Pending merges (${pendingMergeCount})`}
        </button>
        <button type="button" onclick={openReview} title="Open the import review popup">Review…</button>
      </div>
    {/if}
    {#if $routeCandidatesOnly}
      <div class="row route-candidates-bar">
        <span class="grow route-candidates-label" title="Activities that follow a GPS route not yet saved; open one to create its route">
          {discovering ? "Scanning for routes…" : `Potential routes: ${shownCandidates.length} (${candidateIds.size} activities)`}
        </span>
        <button type="button" class="mini" disabled={discovering} onclick={discoverRoutesInList} title="Scan the GPS activities again">Rescan</button>
        <button
          type="button"
          class="mini"
          onclick={() => {
            cancelLocate();
            routeCandidatesOnly.set(false);
          }}
          title="Show every activity again"
          aria-label="Stop showing potential routes"
        >✕</button>
      </div>
    {/if}
    {#if showingStages}
      <div class="row stages-bar">
        <span class="grow">{$activityStages.active ? "Showing hidden activities too" : "Showing hidden activities"}</span>
        {@render stageToggles()}
        <button
          type="button"
          class="mini"
          onclick={() => {
            cancelLocate();
            activityStages.set(ACTIVE_ONLY);
          }}
          title="Show active activities only, as usual"
          aria-label="Stop showing hidden activities"
        >✕</button>
      </div>
    {/if}
    {#if unconfirmedActivityIds.size > 0 || unconfirmedOnly}
      <div class="row unconfirmed-bar">
        <button
          class="grow unconfirmed-filter"
          class:active={unconfirmedOnly}
          onclick={() => {
            cancelLocate();
            unconfirmedOnly = !unconfirmedOnly;
          }}
          title="Filter activities to those containing unconfirmed segments"
        >
          {unconfirmedOnly ? "Showing unconfirmed segments" : `Confirm segments (${unconfirmedActivityIds.size})`}
        </button>
        <button onclick={() => runAction("segments-review")} title="Open the segment review popup">Review…</button>
      </div>
    {/if}
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <ul tabindex="0" onkeydown={keydown} bind:this={listEl}>
    {#each listRows as row (row.kind === "activity" ? `a${row.activity.id}` : `g${row.view.group.id}`)}
      {#if row.kind === "activity"}
        {@render activityItem(row.activity, null)}
      {:else}
        {@render groupItem(row.view)}
        {#if openGroup?.group.id === row.view.group.id}
          {#each row.view.group.members as m, i (i)}
            {@const part = row.view.parts[i]}
            {#if part}
              {@render activityItem(part, m.label)}
            {:else}
              <li class="member timed" class:transition={m.role === "transition"}>
                <span class="bar"></span>
                <div class="grow row muted">
                  <span class="grow">{memberName(m, null)}</span>
                  <span>{duration(m.duration_s)}</span>
                </div>
              </li>
            {/if}
          {/each}
        {/if}
      {/if}
    {:else}
      {#if filtered}
        <li class="muted empty">
          <span>No activities match.</span>
          {#if exprHint}
            <button type="button" class="mini expr-hint-btn" onclick={enableExprMode}>Switch to &gt; expression mode</button>
          {/if}
        </li>
      {:else}
        <li class="muted empty">No activities yet. Drop FIT, GPX or TCX files on the window, or use File → Import.</li>
      {/if}
    {/each}
  </ul>
  {#if effectiveLimit !== null && activities.length >= effectiveLimit}
    <div class="row more-row">
      <button class="grow" onclick={() => (extraLimit += $activityListLimit ?? 200)}>Show more</button>
      <button onclick={() => activityListLimit.set(null)} title="Show every activity in the list">Show all</button>
    </div>
  {/if}
</div>

{#snippet groupItem(v: GroupView)}
  {@const c = v.combined!}
  {@const open = openGroup?.group.id === v.group.id}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <li
    data-activity-id={c.id}
    class="group-row"
    class:selected={c.id === $selectedActivity}
    class:picked={pickedSet.has(c.id)}
    class:open
    onmousedown={pressRow}
    onclick={(e) => clickRow(e, c.id)}
    oncontextmenu={(e) => openMenu(e, c.id)}
  >
    <span class="bar group-bar">
      {#each v.parts as p, i (i)}
        {#if p}<span style:background={SPORT_COLOURS[p.sport]} style:flex-grow={Math.max(1, p.duration_s)}></span>{/if}
      {/each}
    </span>
    <div class="grow">
      <div class="row">
        <span class="fold" aria-hidden="true">{open ? "▾" : "▸"}</span>
        <strong class="grow name">{v.group.name}</strong>
        <span class="chip group-chip" title={`${v.group.members.length} parts`}>{kindTitle(v.group.kind)}</span>
      </div>
      <div class="muted row">
        <span class="grow">{activityTime(c.start_utc, c.tz_offset_s)}</span>
        <span>{duration(c.duration_s)}</span>
        {#if c.distance_m}<span>{distance(c.distance_m, $sportUnits(c.sport, c.sub_sport))}</span>{/if}
      </div>
    </div>
  </li>
{/snippet}

{#snippet activityItem(a: Activity, label: string | null)}
      {@const inGroup = openGroup !== null && $groups.byMember.get(a.id)?.group.id === openGroup.group.id}
      {@const pendingMerge = $pendingMergesByActivity.get(a.id)}
      {@const noteSnippet = text.trim() ? notesMatchSnippet(a.notes_md, text) : null}
      {@const candidate = $routeCandidatesOnly ? candidateFor(shownCandidates, a.id) : null}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        data-activity-id={a.id}
        class:member={inGroup}
        class:transition={inGroup && a.sub_sport === "transition"}
        class:selected={a.id === $selectedActivity}
        class:picked={pickedSet.has(a.id)}
        class:has-unconfirmed={unconfirmedActivityIds.has(a.id)}
        class:has-pending-merge={!!pendingMerge}
        onmousedown={pressRow}
        onclick={(e) => clickRow(e, a.id)}
        oncontextmenu={(e) => openMenu(e, a.id)}
      >
        <span class="bar" style:background={activitySportColour(a)}></span>
        <div class="grow">
          <div class="row">
            <strong class="grow name">{label || a.name}</strong>
            {#if a.sub_sport}<span class="muted sub">{subSportLabel(a.sub_sport)}</span>{/if}
            {#if pendingMerge}<span class="chip pending-merge-chip" title={`Pending import merge waiting for review: “${pendingMerge.activity.name}”`}>merge</span>{/if}
            {#if unconfirmedActivityIds.has(a.id)}<span class="chip unconfirmed-chip" title="Contains an unconfirmed suggested segment">segment?</span>{/if}
            {#if candidate}<span class="chip route-chip" title={`Follows a potential route shared by ${candidate.match_count} activit${candidate.match_count === 1 ? "y" : "ies"}`}>route{candidate.match_count > 1 ? ` ×${candidate.match_count}` : ""}</span>{/if}
            {#if a.is_test}<span class="chip" style:background="var(--accent)">test</span>{/if}
            {#if a.hidden}<span class="chip hidden-chip" title="Merged into another activity; hidden until the merge is undone">merged</span>{/if}
          </div>
          <div class="muted row">
            <span class="grow">{activityTime(a.start_utc, a.tz_offset_s)}</span>
            {#if $showEquipmentInList && (a.equipment_ids?.length ?? 0) > 0}
              <span class="gear" title="Equipment">{heldNames(equipment.all, a.equipment_ids).join(", ")}</span>
            {/if}
            <span>{duration(a.duration_s)}</span>
            {#if a.distance_m}<span>{distance(a.distance_m, $sportUnits(a.sport, a.sub_sport))}</span>{/if}
          </div>
          {#if a.workout_zone || a.workout_code || a.places.length || (a.keywords?.length ?? 0) > 0}
            <div class="muted row">
              {#if a.workout_zone}<span class="zone">Z{a.workout_zone}</span>{/if}
              <span class="grow clip" title={a.workout_code ?? ""}>{a.workout_code ?? ""}</span>
              {#if (a.keywords?.length ?? 0) > 0}<span class="clip kw" title={a.keywords?.join(", ")}>{a.keywords?.join(", ")}</span>{/if}
              {#if a.places.length}<span class="clip place" title={a.places.join(" → ")}>{placeName(a.places[0])}</span>{/if}
            </div>
          {/if}
          {#if noteSnippet}
            <div class="muted note-snippet" title={a.notes_md}>Notes: {noteSnippet}</div>
          {/if}
        </div>
      </li>
{/snippet}

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} onclose={() => (menu = null)} label="Activity actions">
    <button
      type="button"
      role="menuitem"
      disabled={"error" in plan}
      title={"error" in plan ? plan.error : "Group the parts of one session, such as a triathlon's legs and transitions"}
      onclick={() => menuAction("activity-group")}
    >{groupLabel}</button>
    <button
      type="button"
      role="menuitem"
      disabled={editable.length === 0}
      title="Change the sport, sub-sport, workout code and zone, RPE, weight or keywords"
      onclick={editChosen}
    >{editable.length > 1 ? `Edit ${editable.length} activities…` : "Edit details…"}</button>
    <button type="button" role="menuitem" disabled={chosen.length !== 1} onclick={() => menuAction("activity-merge")}>Merge with…</button>
    <button
      type="button"
      role="menuitem"
      disabled={editable.length === 0}
      title="Read again from the original files, replacing streams, laps and totals but keeping the details you set"
      onclick={rereadChosen}
    >{editable.length > 1 ? `Re-read ${editable.length} from files…` : "Re-read from file…"}</button>
    {#if $pickedActivities.length > 0}
      <button type="button" role="menuitem" onclick={() => { pickedActivities.set([]); menu = null; }}>Clear selection</button>
    {/if}
    <hr />
    <button
      type="button"
      role="menuitem"
      class="danger"
      disabled={deletable.length === 0}
      title={editable.length === 0
        ? "A group's own row is not an activity; delete its parts"
        : deletable.length === 0
          ? "Hidden activities come back by undoing their merge, from the merged activity"
          : "Original files are kept, so they can be imported again"}
      onclick={deleteChosen}
    >{deletable.length > 1 ? `Delete ${deletable.length} activities…` : "Delete activity…"}</button>
  </ContextMenu>
{/if}

{#if bulkEditing}
  <BulkEditDialog activities={bulkEditing} onclose={() => (bulkEditing = null)} />
{/if}

{#if expandedSearchOpen}
  <div
    class="floating-search panel"
    role="dialog"
    aria-label="Expanded activity search"
    style:left={floatPos ? `${floatPos.x}px` : undefined}
    style:top={floatPos ? `${floatPos.y}px` : undefined}
    use:escapeClose={() => (expandedSearchOpen = false)}
  >
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="row float-head"
      onpointerdown={onFloatHeaderDown}
      onpointermove={onFloatHeaderMove}
      onpointerup={onFloatHeaderUp}
      onpointercancel={onFloatHeaderUp}
      title="Drag to move · Resize from bottom-right corner"
    >
      <button
        type="button"
        class="expr-toggle"
        class:active={exprMode}
        onclick={toggleExprMode}
        aria-pressed={exprMode}
        title={exprMode
          ? "Expression filter mode active (click to return to plain text search)"
          : "Switch to expression filter mode (or type >)"}
      >&gt;</button>
      <strong class="grow">{exprMode ? "Expression query" : "Search activities"}</strong>
      <span class="muted match-count">{activities.length} shown</span>
      {#if text.trim() || exprMode}
        <button type="button" class="mini" onclick={() => { cancelLocate(); text = ""; exprToggle = false; expandedSearchEl?.focus(); }}>Clear</button>
      {/if}
      <button type="button" class="mini" onclick={() => (expandedSearchOpen = false)} title="Close (Esc)">✕</button>
    </div>

    <textarea
      class="float-input"
      class:expr-active={exprMode}
      class:expr-err={Boolean(exprError)}
      rows="4"
      spellcheck="false"
      placeholder={exprMode
        ? 'e.g. data(["power", "hr"]) && exists(["rpe", "workout_code"]) && !data("cadence")'
        : "Search name, notes, workout code, sub-sport, keywords, places & groups… (or type > for expression mode)"}
      bind:value={text}
      oninput={handleSearchInput}
      onkeydown={handleSearchKeydown}
      bind:this={expandedSearchEl}
    ></textarea>

    {#if exprError}
      <p class="error expr-error">{exprError}</p>
    {:else if exprHint}
      <div class="row expr-hint">
        <span class="grow">Plain-text mode is active — click <code>&gt;</code> to evaluate as an expression.</span>
        <button type="button" class="mini expr-hint-btn" onclick={enableExprMode}>Run as &gt; expression</button>
      </div>
    {/if}

    <div class="float-ref">
      <div class="ref-group">
        <div class="ref-title">Streams — <code>data(...)</code></div>
        <div class="ref-chips">
          {#each QUERY_STREAM_DOCS as item (item.name)}
            <button type="button" class="ref-chip" onclick={() => insertExprSnippet(item.insert)} title={item.detail}>
              <code>{item.name}</code>
            </button>
          {/each}
          {#each extraStreamKeys as extra (extra)}
            <button type="button" class="ref-chip extra" onclick={() => insertExprSnippet(`data(${JSON.stringify(extra)})`)} title="Custom stream in library">
              <code>{extra}</code>
            </button>
          {/each}
        </div>
      </div>

      <div class="ref-group">
        <div class="ref-title">Fields — values &amp; <code>exists(...)</code> / <code>.exists</code></div>
        <div class="ref-chips">
          {#each QUERY_FIELD_DOCS as item (item.name)}
            <button type="button" class="ref-chip" onclick={() => insertExprSnippet(item.insert)} title={`${item.detail} — insert ${item.insert}`}>
              <code>{item.name}</code><span class="ref-kind">{item.kind}</span>
            </button>
          {/each}
        </div>
      </div>

      <div class="ref-group">
        <div class="ref-title">Collections</div>
        <div class="ref-chips">
          {#each QUERY_COLLECTION_DOCS as item (item.name)}
            <button type="button" class="ref-chip" onclick={() => insertExprSnippet(item.insert)} title={item.detail}>
              <code>{item.name}</code>
            </button>
          {/each}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .list {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .filters {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-bottom: 1px solid var(--border);
  }
  .search-row {
    gap: 4px;
    align-items: center;
  }
  .search-wrap {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 0 4px;
    background: var(--bg);
  }
  .search-wrap.expr-active {
    border-color: #2563eb;
  }
  .search-wrap.expr-err {
    border-color: #dc2626;
  }
  .search-input {
    border: none;
    background: transparent;
    width: 100%;
    min-width: 0;
    outline: none;
    padding: 3px 2px;
  }
  .expr-toggle {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: calc(11px * var(--font-scale, 1));
    font-weight: 700;
    padding: 0 5px;
    line-height: 1.45;
    border-radius: 3px;
    border: 1px solid var(--border);
    background: var(--panel-2, rgba(128, 128, 128, 0.08));
    color: var(--muted);
    cursor: pointer;
    flex-shrink: 0;
  }
  .expr-toggle:hover {
    border-color: var(--accent);
    color: var(--fg);
  }
  .expr-toggle.active {
    border-color: #2563eb;
    background: rgba(37, 99, 235, 0.18);
    color: #1d4ed8;
  }
  .expand-btn {
    background: transparent;
    border: none;
    padding: 0 3px;
    font-size: calc(12px * var(--font-scale, 1));
    line-height: 1;
    color: var(--muted);
    cursor: pointer;
    flex-shrink: 0;
  }
  .expand-btn:hover,
  .expand-btn.active {
    color: var(--accent);
  }
  .floating-search {
    position: fixed;
    top: 48px;
    left: 320px;
    width: min(640px, 68vw);
    min-width: 340px;
    max-width: 94vw;
    min-height: 180px;
    max-height: 82vh;
    z-index: 90;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    resize: both;
    overflow: auto;
    box-shadow: 0 12px 36px rgba(0, 0, 0, 0.32);
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--panel);
  }
  .float-head {
    gap: 6px;
    align-items: center;
    cursor: move;
    user-select: none;
  }
  .match-count {
    font-size: calc(11px * var(--font-scale, 1));
    font-variant-numeric: tabular-nums;
  }
  .float-input {
    width: 100%;
    min-height: 76px;
    resize: vertical;
    padding: 6px 8px;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: calc(12.5px * var(--font-scale, 1));
    line-height: 1.45;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg);
    color: var(--fg);
  }
  .float-input.expr-active {
    border-color: #2563eb;
  }
  .float-input.expr-err {
    border-color: #dc2626;
  }
  .float-ref {
    display: grid;
    gap: 6px;
    border-top: 1px solid var(--border);
    padding-top: 6px;
  }
  .expr-error {
    margin: 0;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .expr-hint {
    align-items: center;
    gap: 6px;
    padding: 4px 6px;
    border-radius: 5px;
    border: 1px solid rgba(37, 99, 235, 0.35);
    background: rgba(37, 99, 235, 0.08);
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--fg);
  }
  .expr-hint-btn {
    border-color: #2563eb;
    background: rgba(37, 99, 235, 0.16);
    color: #1d4ed8;
    font-weight: 600;
  }
  .expr-hint-btn:hover {
    background: rgba(37, 99, 235, 0.25);
  }
  .mini {
    padding: 2px 6px;
    font-size: calc(11px * var(--font-scale, 1));
    white-space: nowrap;
  }
  .active-btn {
    border-color: var(--accent);
    background: var(--selection);
    font-weight: 600;
  }
  .help-box {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 6px 8px;
    background: var(--panel-2, rgba(128, 128, 128, 0.06));
    font-size: calc(11px * var(--font-scale, 1));
    display: grid;
    gap: 7px;
    max-height: 55vh;
    overflow: auto;
  }
  .help-desc {
    margin: 0;
    line-height: 1.4;
  }
  .ref-group {
    display: grid;
    gap: 4px;
  }
  .ref-title {
    font-weight: 600;
    font-size: calc(10.5px * var(--font-scale, 1));
    color: var(--muted);
  }
  .ref-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .ref-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 6px;
    font-size: calc(10.5px * var(--font-scale, 1));
    cursor: pointer;
  }
  .ref-chip.extra {
    border-style: dashed;
  }
  .ref-count {
    font-size: calc(9.5px * var(--font-scale, 1));
    color: var(--muted);
  }
  .ref-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(112px, 1fr));
    gap: 3px;
  }
  .ref-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 4px;
    padding: 2px 5px;
    font-size: calc(10.5px * var(--font-scale, 1));
    text-align: left;
    cursor: pointer;
  }
  .ref-kind {
    font-size: calc(9.5px * var(--font-scale, 1));
    color: var(--muted);
  }
  .note-snippet {
    font-size: calc(11px * var(--font-scale, 1));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    margin-top: 1px;
  }
  .examples {
    display: grid;
    gap: 4px;
  }
  .example-btn {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    text-align: left;
    padding: 3px 6px;
    font-size: calc(10.5px * var(--font-scale, 1));
  }
  .example-btn code {
    font-size: calc(10px * var(--font-scale, 1));
    color: var(--muted);
    white-space: normal;
    word-break: break-all;
  }
  .filter-drawer {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--panel-2, rgba(128, 128, 128, 0.05));
    max-height: 52vh;
    overflow: auto;
  }
  .filter-row {
    display: flex;
    gap: 4px;
    align-items: center;
    flex-wrap: wrap;
  }
  .filter-row select,
  .jump-date {
    min-width: 0;
  }
  .filter-block {
    display: grid;
    gap: 4px;
  }
  .stream-head {
    gap: 6px;
    align-items: center;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .stream-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .chip-btn {
    padding: 1px 6px;
    font-size: calc(11px * var(--font-scale, 1));
  }
  .chip-btn.active {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
  }
  .clause-ctl {
    display: inline-flex;
    gap: 2px;
    align-items: center;
    flex-shrink: 0;
  }
  .op-select {
    font-size: calc(10.5px * var(--font-scale, 1));
    padding: 1px 2px;
    width: auto;
  }
  .neg-btn {
    padding: 1px 5px;
    font-size: calc(10.5px * var(--font-scale, 1));
    font-weight: 700;
  }
  .neg-btn.active {
    background: #dc2626;
    border-color: #b91c1c;
    color: #fff;
  }
  .drawer-foot {
    gap: 6px;
    padding-top: 4px;
    border-top: 1px solid var(--border);
  }
  .clip {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .place {
    max-width: 45%;
  }
  .zone {
    font-weight: 600;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    flex: 1;
    outline: none;
  }
  li {
    display: flex;
    gap: 8px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--border);
    cursor: pointer;
  }
  li.selected {
    background: var(--selection);
  }
  .bar {
    width: 4px;
    border-radius: 2px;
  }
  /* A group folded into one row; its parts show beneath it while open. */
  .group-bar {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .group-bar > span {
    flex-basis: 0;
    min-height: 2px;
  }
  .fold {
    width: 1em;
    color: var(--muted);
  }
  .group-chip {
    background: var(--accent);
  }
  li.group-row.open {
    border-left: 3px solid var(--accent);
  }
  li.member {
    margin-left: 12px;
    padding-left: 10px;
    border-left: 3px solid var(--accent);
    background: color-mix(in srgb, var(--accent) 7%, transparent);
  }
  li.member.selected {
    background: var(--selection);
  }
  li.member.transition {
    font-size: 0.92em;
  }
  li.timed {
    cursor: default;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    white-space: nowrap;
  }
  .gear {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .empty {
    cursor: default;
    white-space: normal;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  .more-row {
    gap: 6px;
    padding: 6px 8px;
    border-top: 1px solid var(--border);
  }
  .unconfirmed-bar,
  .pending-merge-bar,
  .route-candidates-bar {
    gap: 6px;
  }
  .route-candidates-bar {
    align-items: center;
    padding: 3px 6px;
    border: 1px solid #2563eb;
    border-radius: 5px;
    background: rgba(37, 99, 235, 0.1);
  }
  .stages-bar {
    gap: 6px;
    align-items: center;
    padding: 3px 6px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--panel-2);
  }
  .stage-toggles {
    display: inline-flex;
    gap: 10px;
  }
  .hidden-chip {
    background: var(--muted);
  }
  .route-candidates-label {
    color: #1d4ed8;
    font-weight: 600;
  }
  .route-chip {
    background: rgba(37, 99, 235, 0.14);
    color: #1d4ed8;
    border: 1px solid #2563eb;
  }
  .pending-merge-filter {
    border-color: #ea580c;
    background: rgba(234, 88, 12, 0.14);
    color: #c2410c;
    font-weight: 600;
  }
  .pending-merge-filter.active {
    background: #ea580c;
    color: #fff;
  }
  li.has-pending-merge {
    box-shadow: inset 4px 0 0 #ea580c;
    background: rgba(234, 88, 12, 0.09);
  }
  li.has-pending-merge.selected {
    background: color-mix(in srgb, var(--selection) 72%, rgba(234, 88, 12, 0.28));
  }
  .pending-merge-chip {
    background: #ea580c;
    color: #fff;
    border: 1px solid #c2410c;
    font-weight: 600;
  }
  .unconfirmed-filter {
    border-color: #d97706;
    background: rgba(245, 158, 11, 0.14);
    color: #b45309;
    font-weight: 600;
  }
  .unconfirmed-filter.active {
    background: #d97706;
    color: #fff;
  }
  li.has-unconfirmed {
    box-shadow: inset 3px 0 0 #d97706;
  }
  .unconfirmed-chip {
    background: rgba(245, 158, 11, 0.2);
    color: #b45309;
    border: 1px solid #d97706;
  }
  .kw {
    max-width: 35%;
    font-style: italic;
  }
  /* Picked rows show over the merge, segment and group tints, as the
     selected row does; they come last so they win over those. */
  li.picked {
    background: color-mix(in srgb, var(--selection) 70%, transparent);
    box-shadow: inset 3px 0 0 var(--accent);
  }
  li.has-pending-merge.picked {
    background: color-mix(in srgb, var(--selection) 62%, rgba(234, 88, 12, 0.22));
    box-shadow:
      inset 4px 0 0 #ea580c,
      inset 7px 0 0 var(--accent);
  }
  li.has-unconfirmed.picked {
    box-shadow:
      inset 3px 0 0 #d97706,
      inset 6px 0 0 var(--accent);
  }
  li.picked.selected {
    background: var(--selection);
  }
  li.has-pending-merge.picked.selected {
    background: color-mix(in srgb, var(--selection) 72%, rgba(234, 88, 12, 0.28));
  }
</style>
