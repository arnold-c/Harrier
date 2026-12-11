// Pure helpers for the Activities view period selector: combines "All years",
// calendar years, and the Overview's hierarchical seasons / training blocks /
// phases into a searchable, keyboard-navigable option list.

import type { Season, SeasonKind } from "../api/bindings";
import { fuzzyScore } from "./fuzzy";
import { flattenSeasonTree } from "./seasons";

export type PeriodValue =
  | { kind: "all" }
  | { kind: "year"; year: string }
  | { kind: "season"; id: number };

export interface PeriodOption {
  key: string;
  value: PeriodValue;
  section: "all" | "years" | "seasons";
  label: string;
  /** Ancestor names from top-level season down to direct parent. */
  ancestors: string[];
  /** Tree depth in the hierarchy (0 for top-level seasons, years, and "All years"). */
  depth: number;
  seasonKind: SeasonKind | null;
  colour: string | null;
  /** Inclusive YYYY-MM-DD bounds, or null for "All years". */
  from: string | null;
  to: string | null;
  /** Combined haystack for fuzzy search across ancestors, name, kind, and dates. */
  searchText: string;
}

export function periodKey(value: PeriodValue): string {
  if (value.kind === "all") return "all";
  if (value.kind === "year") return `year:${value.year}`;
  return `season:${value.id}`;
}

export function periodsEqual(a: PeriodValue, b: PeriodValue): boolean {
  if (a.kind !== b.kind) return false;
  if (a.kind === "year" && b.kind === "year") return a.year === b.year;
  if (a.kind === "season" && b.kind === "season") return a.id === b.id;
  return true;
}

/** Resolves the inclusive date bounds for a selected period. */
export function resolvePeriodBounds(
  value: PeriodValue,
  seasons: Season[],
): { from: string | null; to: string | null } {
  if (value.kind === "all") return { from: null, to: null };
  if (value.kind === "year") return { from: `${value.year}-01-01`, to: `${value.year}-12-31` };
  const s = seasons.find((x) => x.id === value.id);
  return s ? { from: s.start_date, to: s.end_date } : { from: null, to: null };
}

function ancestorNames(season: Season, byId: Map<number, Season>): string[] {
  const names: string[] = [];
  const seen = new Set<number>();
  if (season.id !== null) seen.add(season.id);
  let pid = season.parent_id;
  while (pid !== null && !seen.has(pid)) {
    const parent = byId.get(pid);
    if (!parent) break;
    seen.add(pid);
    names.push(parent.name);
    pid = parent.parent_id;
  }
  names.reverse();
  return names;
}

/**
 * Builds the flat display list for the period dropdown:
 * "All years", then calendar years (newest first), then the Overview's
 * season -> block -> phase hierarchy in pre-order tree order.
 */
export function buildPeriodOptions(years: string[], seasons: Season[]): PeriodOption[] {
  const options: PeriodOption[] = [
    {
      key: "all",
      value: { kind: "all" },
      section: "all",
      label: "All years",
      ancestors: [],
      depth: 0,
      seasonKind: null,
      colour: null,
      from: null,
      to: null,
      searchText: "All years",
    },
  ];

  for (const y of years) {
    if (!y) continue;
    options.push({
      key: `year:${y}`,
      value: { kind: "year", year: y },
      section: "years",
      label: y,
      ancestors: [],
      depth: 0,
      seasonKind: null,
      colour: null,
      from: `${y}-01-01`,
      to: `${y}-12-31`,
      searchText: `${y} year`,
    });
  }

  const byId = new Map<number, Season>();
  for (const s of seasons) {
    if (s.id !== null) byId.set(s.id, s);
  }

  for (const row of flattenSeasonTree(seasons)) {
    const s = row.season;
    if (s.id === null) continue;
    const ancestors = ancestorNames(s, byId);
    const yearsInSpan = [...new Set([s.start_date.slice(0, 4), s.end_date.slice(0, 4)].filter(Boolean))];
    const searchParts = [...ancestors, s.name, s.kind, ...yearsInSpan];
    options.push({
      key: `season:${s.id}`,
      value: { kind: "season", id: s.id },
      section: "seasons",
      label: s.name,
      ancestors,
      depth: row.depth,
      seasonKind: s.kind,
      colour: s.colour,
      from: s.start_date,
      to: s.end_date,
      searchText: searchParts.join(" "),
    });
  }

  return options;
}

/**
 * Filters period options by a multi-word fuzzy query (e.g. "2018 pha").
 * A blank query keeps the full hierarchical order; non-blank queries match
 * across ancestor path, item name, kind ("season" / "block" / "phase"), and
 * span years, ranking direct name matches ahead of ancestor-only or kind-only matches.
 */
export function filterPeriodOptions(options: PeriodOption[], query: string): PeriodOption[] {
  const trimmed = query.trim();
  if (!trimmed) return options;

  const words = trimmed.toLowerCase().split(/\s+/).filter(Boolean);
  const lastWord = words[words.length - 1] ?? "";

  return options
    .map((option, index) => {
      const base = fuzzyScore(trimmed, option.searchText);
      if (base === null) return null;

      let bonus = 0;
      const ownNameScore = fuzzyScore(trimmed, option.label);
      if (ownNameScore !== null) {
        bonus += 25;
      } else if (lastWord && fuzzyScore(lastWord, option.label) !== null) {
        // E.g. "2018 pha" matching "Phase 1" directly on its own label ranks
        // ahead of a phase named "Peak" that only matches via its kind "phase".
        bonus += 15;
      } else if (option.seasonKind && lastWord && fuzzyScore(lastWord, option.seasonKind) !== null) {
        bonus += 5;
      }

      return { option, index, score: base + bonus };
    })
    .filter((m): m is { option: PeriodOption; index: number; score: number } => m !== null)
    .sort((a, b) => b.score - a.score || a.index - b.index)
    .map((m) => m.option);
}

/** Human-readable tooltip / full path for a period option. */
export function periodOptionTitle(opt: PeriodOption): string {
  if (opt.value.kind === "all") return "All years";
  if (opt.value.kind === "year") return `Year ${opt.label}`;
  const path = [...opt.ancestors, opt.label].join(" › ");
  const kind = opt.seasonKind ? ` (${opt.seasonKind})` : "";
  const dates = opt.from && opt.to ? ` · ${opt.from} – ${opt.to}` : "";
  return `${path}${kind}${dates}`;
}
