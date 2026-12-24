// Safe, zero-eval JS/Python-like expression parser and evaluator for filtering
// activities in the search bar (prefixed with `>` or `=`, or toggled via the
// search bar's expr button), plus AND/OR/XOR clause combination helpers for
// the collapsible sidebar filters.

import type { Activity, Equipment, Season, SegmentInfo } from "../api/bindings";
import { activityDate } from "./format";

export type CombineOp = "and" | "or" | "xor";

export interface ActivityQueryContext {
  activity: Activity;
  date: string;
  year: string;
  /** Lowercase stream keys present on the activity (e.g. "power", "hr", "cadence", "speed", "alt", "gps"). */
  streams: string[];
  /** Names of all matched segments (partial + route). */
  segmentNames: string[];
  /** Names of matched full-route segments (`is_route === true`). */
  routeNames: string[];
  /** IDs of all matched segments & routes. */
  segmentIds: number[];
  /** Season/block/phase names covering the activity date, plus its 4-digit year. */
  seasonNames: string[];
  /** The activity's equipment, one item per category. */
  equipment: Equipment[];
}

export function buildActivityQueryContext(
  activity: Activity,
  streams: string[],
  segmentIds: number[],
  segmentsById: Map<number, SegmentInfo>,
  seasons: Season[],
  equipmentById: Map<number, Equipment> = new Map(),
): ActivityQueryContext {
  const date = activityDate(activity.start_utc, activity.tz_offset_s);
  const year = date.slice(0, 4);
  const segmentNames: string[] = [];
  const routeNames: string[] = [];
  for (const sid of segmentIds) {
    const seg = segmentsById.get(sid);
    if (!seg) continue;
    segmentNames.push(seg.name);
    if (seg.is_route) routeNames.push(seg.name);
  }
  const seasonNames: string[] = [year];
  for (const s of seasons) {
    if (date >= s.start_date && date <= s.end_date) {
      seasonNames.push(s.name);
    }
  }
  return {
    activity,
    date,
    year,
    streams: streams.map((s) => s.toLowerCase()),
    segmentNames,
    routeNames,
    segmentIds,
    seasonNames,
    equipment: (activity.equipment_ids ?? []).flatMap((id) => equipmentById.get(id) ?? []),
  };
}

/** True when the search bar text uses the `>` (or legacy `=`) expression prefix. */
export function isExpressionQuery(raw: string): boolean {
  const t = raw.trimStart();
  return t.startsWith(">") || t.startsWith("=");
}

export function stripQueryPrefix(raw: string): string {
  const t = raw.trimStart();
  return t.startsWith(">") || t.startsWith("=") ? t.slice(1).trim() : t;
}

const EXPR_HINT_RE =
  /(?:\.exists\b|\.(?:includes|contains|some|any|every|all|map|filter|match|startsWith|endsWith|length|len)\b|\b(?:exists|exists_any|data|streams|segment|route|season|workout|keyword|tag|place|equipment|gear|contains|contains_any|has|attribute|attr)\s*\(|&&|\|\||=>|==|!=|>=|<=|~=|\/[^/\s]+\/[a-z]*)/i;

/**
 * True when plain-text input looks like an expression query (e.g. `rpe.exists`
 * or `data("power") && rpe >= 7`) that compiles cleanly if switched to `>` mode.
 */
export function looksLikeExpression(raw: string): boolean {
  const t = raw.trim();
  if (!t || isExpressionQuery(t)) return false;
  if (!EXPR_HINT_RE.test(t)) return false;
  return compileActivityQuery(t).ok;
}

export interface QueryDocItem {
  name: string;
  aliases?: string[];
  kind: string;
  detail: string;
  insert: string;
}

/** Standard recorded time-series streams queried via `data(...)` or `data`. */
export const QUERY_STREAM_DOCS: QueryDocItem[] = [
  { name: "power", aliases: ["watts"], kind: "stream", detail: "Power (W)", insert: 'data("power")' },
  { name: "hr", aliases: ["heart_rate"], kind: "stream", detail: "Heart rate (bpm)", insert: 'data("hr")' },
  { name: "cadence", kind: "stream", detail: "Cadence (rpm / spm)", insert: 'data("cadence")' },
  { name: "speed", aliases: ["pace"], kind: "stream", detail: "Speed / pace", insert: 'data("speed")' },
  { name: "alt", aliases: ["altitude", "elevation"], kind: "stream", detail: "Elevation", insert: 'data("alt")' },
  { name: "gps", aliases: ["lat", "lon"], kind: "stream", detail: "GPS coordinates", insert: 'data("gps")' },
  { name: "temp", aliases: ["temperature"], kind: "stream", detail: "Temperature", insert: 'data("temp")' },
];

/** Activity fields available directly as values (`rpe >= 8`) or existence checks (`exists("rpe")`, `rpe.exists`). */
export const QUERY_FIELD_DOCS: QueryDocItem[] = [
  { name: "rpe", kind: "number?", detail: "Session RPE (1–10)", insert: "rpe >= 7" },
  { name: "zone", aliases: ["workout_zone"], kind: "number?", detail: "Target workout zone (1–7)", insert: "zone == 4" },
  { name: "workout_code", aliases: ["workout"], kind: "text?", detail: "Workout label (e.g. 5x10min)", insert: 'workout("5x10")' },
  { name: "weight", aliases: ["weight_kg"], kind: "number?", detail: "Per-activity body weight (kg)", insert: "weight.exists" },
  { name: "notes", aliases: ["notes_md"], kind: "text", detail: "Activity notes", insert: 'notes.includes("felt")' },
  { name: "keywords", aliases: ["tags"], kind: "list", detail: "Tags / keywords", insert: 'keywords.includes("Race")' },
  { name: "sport", kind: "text", detail: "Sport (bike, run, swim, …)", insert: 'sport == "bike"' },
  { name: "sub_sport", kind: "text?", detail: "Sub-sport (road, gravel, …)", insert: 'sub_sport == "road"' },
  { name: "device", kind: "text?", detail: "Recording device", insert: 'device.includes("Garmin")' },
  { name: "bike", kind: "text?", detail: "The bike's name", insert: 'sport == "bike" && !bike.exists' },
  { name: "name", aliases: ["title"], kind: "text", detail: "Activity title", insert: 'name.includes("Tempo")' },
  { name: "duration", aliases: ["duration_s"], kind: "time", detail: "Elapsed time (use s, min, h)", insert: "duration >= 60min" },
  { name: "moving", aliases: ["moving_s"], kind: "time", detail: "Moving time", insert: "moving >= 45min" },
  { name: "distance", aliases: ["distance_m"], kind: "dist", detail: "Distance (use km, mi)", insert: "distance >= 40km" },
  { name: "ascent", aliases: ["ascent_m"], kind: "number", detail: "Elevation gain (m)", insert: "ascent >= 500" },
  { name: "is_test", aliases: ["test"], kind: "bool", detail: "Marked as a test effort", insert: "is_test" },
  { name: "date", kind: "text", detail: "Local date (YYYY-MM-DD)", insert: 'date >= "2025-01-01"' },
  { name: "year", kind: "number", detail: "Calendar year", insert: "year == 2025" },
];

/** Collections linked to each activity (support `.includes()`, `.some()`, `.every()`, `.map()`, `.filter()`, plus helper calls). */
export const QUERY_COLLECTION_DOCS: QueryDocItem[] = [
  { name: "segments", kind: "list", detail: "Matched segment names", insert: 'segment("climb")' },
  { name: "routes", kind: "list", detail: "Matched full-route names", insert: 'route("loop")' },
  { name: "seasons", kind: "list", detail: "Covering seasons / blocks / phases / year", insert: 'season("phase.*")' },
  { name: "places", kind: "list", detail: "Locations passed along GPS route", insert: 'place("London")' },
  { name: "equipment", aliases: ["gear"], kind: "list", detail: "Names of the equipment used", insert: 'equipment("Druid")' },
  {
    name: "equipment_categories",
    kind: "list",
    detail: "Categories of the equipment used (bike, shoes, …)",
    insert: '!equipment_categories.includes("shoes")',
  },
  {
    name: "equipment_sports",
    kind: "list",
    detail: "Sports the equipment used is for",
    insert: "equipment_sports.some(s => s != sport)",
  },
];

// ── Tokenizer ────────────────────────────────────────────────────────────────

type TokKind =
  | "number"
  | "string"
  | "regex"
  | "ident"
  | "lparen"
  | "rparen"
  | "lbrack"
  | "rbrack"
  | "comma"
  | "dot"
  | "arrow"
  | "op"
  | "eof";

interface Token {
  kind: TokKind;
  value: string;
  num?: number;
  flags?: string;
  pos: number;
}

export class QuerySyntaxError extends Error {
  pos: number;
  constructor(message: string, pos: number) {
    super(message);
    this.name = "QuerySyntaxError";
    this.pos = pos;
  }
}

const UNIT_FACTORS: Record<string, number> = {
  s: 1,
  sec: 1,
  min: 60,
  h: 3600,
  hr: 3600,
  km: 1000,
  mi: 1609.344,
};

const CAN_PRECEDE_REGEX = new Set<TokKind>(["lparen", "lbrack", "comma", "op", "arrow"]);

function tokenize(src: string): Token[] {
  const tokens: Token[] = [];
  let i = 0;
  const n = src.length;

  while (i < n) {
    const ch = src[i];
    if (/\s/.test(ch)) {
      i++;
      continue;
    }

    const pos = i;

    // String literal
    if (ch === '"' || ch === "'") {
      const quote = ch;
      i++;
      let out = "";
      let closed = false;
      while (i < n) {
        if (src[i] === "\\" && i + 1 < n) {
          const esc = src[i + 1];
          out += esc === "n" ? "\n" : esc === "t" ? "\t" : esc;
          i += 2;
        } else if (src[i] === quote) {
          i++;
          closed = true;
          break;
        } else {
          out += src[i++];
        }
      }
      if (!closed) throw new QuerySyntaxError("Unterminated string literal", pos);
      tokens.push({ kind: "string", value: out, pos });
      continue;
    }

    // Regex literal `/pattern/flags` when `/` is in value position
    const prev = tokens[tokens.length - 1];
    const regexAllowed = !prev || CAN_PRECEDE_REGEX.has(prev.kind);
    if (ch === "/" && regexAllowed) {
      i++;
      let pat = "";
      let closed = false;
      while (i < n) {
        if (src[i] === "\\" && i + 1 < n) {
          pat += src[i] + src[i + 1];
          i += 2;
        } else if (src[i] === "/") {
          i++;
          closed = true;
          break;
        } else {
          pat += src[i++];
        }
      }
      if (!closed) throw new QuerySyntaxError("Unterminated regex literal", pos);
      let flags = "";
      while (i < n && /[a-z]/i.test(src[i])) flags += src[i++];
      tokens.push({ kind: "regex", value: pat, flags, pos });
      continue;
    }

    // Number literal with optional unit (e.g. 60min, 1.5h, 50km)
    if (/[0-9]/.test(ch) || (ch === "." && i + 1 < n && /[0-9]/.test(src[i + 1]))) {
      let numStr = "";
      while (i < n && /[0-9.]/.test(src[i])) numStr += src[i++];
      let unit = "";
      while (i < n && /[a-z]/i.test(src[i])) unit += src[i++];
      const base = Number(numStr);
      if (!Number.isFinite(base)) throw new QuerySyntaxError(`Invalid number “${numStr}”`, pos);
      let num = base;
      if (unit) {
        const factor = UNIT_FACTORS[unit.toLowerCase()];
        if (factor === undefined) {
          throw new QuerySyntaxError(`Unknown unit “${unit}” (use s, min, h, km, mi)`, pos);
        }
        num = base * factor;
      }
      tokens.push({ kind: "number", value: numStr + unit, num, pos });
      continue;
    }

    // Multi-character operators
    const two = src.slice(i, i + 2);
    if (two === "=>") {
      tokens.push({ kind: "arrow", value: two, pos });
      i += 2;
      continue;
    }
    if (["&&", "||", "==", "!=", "<=", ">=", "~="].includes(two)) {
      tokens.push({ kind: "op", value: two, pos });
      i += 2;
      continue;
    }

    // Single-character punctuation & operators
    if (ch === "(") { tokens.push({ kind: "lparen", value: ch, pos }); i++; continue; }
    if (ch === ")") { tokens.push({ kind: "rparen", value: ch, pos }); i++; continue; }
    if (ch === "[") { tokens.push({ kind: "lbrack", value: ch, pos }); i++; continue; }
    if (ch === "]") { tokens.push({ kind: "rbrack", value: ch, pos }); i++; continue; }
    if (ch === ",") { tokens.push({ kind: "comma", value: ch, pos }); i++; continue; }
    if (ch === ".") { tokens.push({ kind: "dot", value: ch, pos }); i++; continue; }
    if ("!^<>+-*/".includes(ch)) {
      tokens.push({ kind: "op", value: ch, pos });
      i++;
      continue;
    }

    // Identifiers and keyword operators
    if (/[A-Za-z_]/.test(ch)) {
      let id = "";
      while (i < n && /[A-Za-z0-9_]/.test(src[i])) id += src[i++];
      const low = id.toLowerCase();
      if (low === "and" || low === "or" || low === "xor" || low === "not" || low === "in") {
        tokens.push({ kind: "op", value: low, pos });
      } else {
        tokens.push({ kind: "ident", value: id, pos });
      }
      continue;
    }

    throw new QuerySyntaxError(`Unexpected character “${ch}”`, pos);
  }

  tokens.push({ kind: "eof", value: "", pos: n });
  return tokens;
}

// ── AST & Recursive-Descent Parser ───────────────────────────────────────────

type Expr =
  | { type: "lit"; value: QVal }
  | { type: "ident"; name: string; pos: number }
  | { type: "array"; items: Expr[] }
  | { type: "unary"; op: "!" | "-"; arg: Expr }
  | { type: "binary"; op: string; left: Expr; right: Expr }
  | { type: "member"; obj: Expr; prop: string; pos: number }
  | { type: "index"; obj: Expr; idx: Expr; pos: number }
  | { type: "call"; callee: Expr; args: Expr[]; pos: number }
  | { type: "lambda"; params: string[]; body: Expr };

type QFn = (args: QVal[], ctx: ActivityQueryContext, env: Env) => QVal;
type QVal = string | number | boolean | null | RegExp | QVal[] | { __fn: QFn };
type Env = Record<string, QVal>;

class Parser {
  private tokens: Token[];
  private pos = 0;

  constructor(tokens: Token[]) {
    this.tokens = tokens;
  }

  private peek(offset = 0): Token {
    return this.tokens[Math.min(this.pos + offset, this.tokens.length - 1)];
  }

  private next(): Token {
    return this.tokens[this.pos++];
  }

  private matchOp(...ops: string[]): Token | null {
    const t = this.peek();
    if (t.kind === "op" && ops.includes(t.value)) return this.next();
    return null;
  }

  private expect(kind: TokKind, msg: string): Token {
    const t = this.peek();
    if (t.kind !== kind) throw new QuerySyntaxError(msg, t.pos);
    return this.next();
  }

  parse(): Expr {
    const e = this.parseLambda();
    const end = this.peek();
    if (end.kind !== "eof") {
      throw new QuerySyntaxError(`Unexpected token “${end.value}”`, end.pos);
    }
    return e;
  }

  private parseLambda(): Expr {
    // Single-param arrow: `x => body`
    if (this.peek(0).kind === "ident" && this.peek(1).kind === "arrow") {
      const param = this.next().value;
      this.next(); // =>
      return { type: "lambda", params: [param], body: this.parseLambda() };
    }
    // Multi-param arrow: `(x, i) => body` or `() => body`
    if (this.peek(0).kind === "lparen") {
      const saved = this.pos;
      this.next();
      const params: string[] = [];
      let ok = true;
      if (this.peek().kind !== "rparen") {
        while (true) {
          if (this.peek().kind !== "ident") {
            ok = false;
            break;
          }
          params.push(this.next().value);
          if (this.peek().kind === "comma") {
            this.next();
          } else {
            break;
          }
        }
      }
      if (ok && this.peek().kind === "rparen" && this.peek(1).kind === "arrow") {
        this.next(); // )
        this.next(); // =>
        return { type: "lambda", params, body: this.parseLambda() };
      }
      this.pos = saved;
    }
    return this.parseOr();
  }

  private parseOr(): Expr {
    let left = this.parseXor();
    while (this.matchOp("||", "or")) {
      left = { type: "binary", op: "||", left, right: this.parseXor() };
    }
    return left;
  }

  private parseXor(): Expr {
    let left = this.parseAnd();
    while (this.matchOp("^", "xor")) {
      left = { type: "binary", op: "^", left, right: this.parseAnd() };
    }
    return left;
  }

  private parseAnd(): Expr {
    let left = this.parseUnary();
    while (this.matchOp("&&", "and")) {
      left = { type: "binary", op: "&&", left, right: this.parseUnary() };
    }
    return left;
  }

  private parseUnary(): Expr {
    if (this.matchOp("!", "not")) {
      return { type: "unary", op: "!", arg: this.parseUnary() };
    }
    return this.parseCompare();
  }

  private parseCompare(): Expr {
    let left = this.parseAdd();
    while (true) {
      if (this.peek().kind === "op" && this.peek().value === "not" && this.peek(1).kind === "op" && this.peek(1).value === "in") {
        this.next();
        this.next();
        left = { type: "binary", op: "not_in", left, right: this.parseAdd() };
        continue;
      }
      const op = this.matchOp("==", "!=", "<", "<=", ">", ">=", "~=", "in");
      if (!op) break;
      left = { type: "binary", op: op.value, left, right: this.parseAdd() };
    }
    return left;
  }

  private parseAdd(): Expr {
    let left = this.parseMul();
    while (true) {
      const op = this.matchOp("+", "-");
      if (!op) break;
      left = { type: "binary", op: op.value, left, right: this.parseMul() };
    }
    return left;
  }

  private parseMul(): Expr {
    let left = this.parseNeg();
    while (true) {
      const op = this.matchOp("*", "/");
      if (!op) break;
      left = { type: "binary", op: op.value, left, right: this.parseNeg() };
    }
    return left;
  }

  private parseNeg(): Expr {
    if (this.matchOp("-")) {
      return { type: "unary", op: "-", arg: this.parseNeg() };
    }
    return this.parsePostfix();
  }

  private parsePostfix(): Expr {
    let expr = this.parsePrimary();
    while (true) {
      if (this.peek().kind === "dot") {
        const dot = this.next();
        const prop = this.peek();
        if (prop.kind !== "ident" && prop.kind !== "op") {
          throw new QuerySyntaxError("Expected property name after '.'", prop.pos);
        }
        this.next();
        expr = { type: "member", obj: expr, prop: prop.value, pos: dot.pos };
      } else if (this.peek().kind === "lparen") {
        const lp = this.next();
        const args: Expr[] = [];
        if (this.peek().kind !== "rparen") {
          while (true) {
            args.push(this.parseLambda());
            if (this.peek().kind === "comma") this.next();
            else break;
          }
        }
        this.expect("rparen", "Expected ')' after arguments");
        expr = { type: "call", callee: expr, args, pos: lp.pos };
      } else if (this.peek().kind === "lbrack") {
        const lb = this.next();
        const idx = this.parseLambda();
        this.expect("rbrack", "Expected ']' after index");
        expr = { type: "index", obj: expr, idx, pos: lb.pos };
      } else {
        break;
      }
    }
    return expr;
  }

  private parsePrimary(): Expr {
    const t = this.peek();
    if (t.kind === "number") {
      this.next();
      return { type: "lit", value: t.num! };
    }
    if (t.kind === "string") {
      this.next();
      return { type: "lit", value: t.value };
    }
    if (t.kind === "regex") {
      this.next();
      try {
        return { type: "lit", value: new RegExp(t.value, t.flags || "i") };
      } catch {
        throw new QuerySyntaxError(`Invalid regex /${t.value}/`, t.pos);
      }
    }
    if (t.kind === "ident") {
      this.next();
      const low = t.value.toLowerCase();
      if (low === "true") return { type: "lit", value: true };
      if (low === "false") return { type: "lit", value: false };
      if (low === "null" || low === "none") return { type: "lit", value: null };
      return { type: "ident", name: t.value, pos: t.pos };
    }
    if (t.kind === "lparen") {
      this.next();
      const inner = this.parseLambda();
      this.expect("rparen", "Expected ')'");
      return inner;
    }
    if (t.kind === "lbrack") {
      this.next();
      const items: Expr[] = [];
      if (this.peek().kind !== "rbrack") {
        while (true) {
          items.push(this.parseLambda());
          if (this.peek().kind === "comma") {
            this.next();
            if (this.peek().kind === "rbrack") break;
          } else {
            break;
          }
        }
      }
      this.expect("rbrack", "Expected ']'");
      return { type: "array", items };
    }
    throw new QuerySyntaxError(
      t.kind === "eof" ? "Unexpected end of expression" : `Unexpected token “${t.value}”`,
      t.pos,
    );
  }
}

// ── Evaluator ────────────────────────────────────────────────────────────────

function isFn(v: QVal): v is { __fn: QFn } {
  return typeof v === "object" && v !== null && !Array.isArray(v) && !(v instanceof RegExp) && "__fn" in v;
}

function truthy(v: QVal): boolean {
  if (Array.isArray(v)) return v.length > 0;
  return Boolean(v);
}

const STREAM_ALIASES: Record<string, string> = {
  power: "power",
  watts: "power",
  hr: "hr",
  heart_rate: "hr",
  heartrate: "hr",
  cadence: "cadence",
  speed: "speed",
  pace: "speed",
  alt: "alt",
  altitude: "alt",
  elevation: "alt",
  gps: "gps",
  lat: "gps",
  lon: "gps",
  temp: "temp",
  temperature: "temp",
};

function normStream(name: string): string {
  const k = name.trim().toLowerCase();
  return STREAM_ALIASES[k] ?? k;
}

function matchesPattern(haystack: string, pattern: QVal): boolean {
  if (pattern instanceof RegExp) return pattern.test(haystack);
  const p = String(pattern ?? "");
  if (!p) return false;
  // Treat strings containing regex metacharacters like `.*`, `^`, `$`, `|` as regexes
  // so `season("phase.*")` works cleanly out of the box.
  if (/[.*+?^$|[\]()]/.test(p)) {
    try {
      return new RegExp(p, "i").test(haystack);
    } catch {
      // Fall back to plain substring match on malformed regex text.
    }
  }
  return haystack.toLowerCase().includes(p.toLowerCase());
}

function listMatchesOne(list: string[], needle: QVal): boolean {
  if (Array.isArray(needle)) {
    return needle.every((item) => listMatchesOne(list, item));
  }
  return list.some((entry) => matchesPattern(entry, needle));
}

const KNOWN_FIELD_NAMES = new Set([
  "rpe",
  "weight",
  "weight_kg",
  "zone",
  "workout_zone",
  "workout",
  "workout_code",
  "notes",
  "notes_md",
  "keywords",
  "tags",
  "sub_sport",
  "subsport",
  "sport",
  "name",
  "title",
  "device",
  "distance",
  "distance_m",
  "duration",
  "duration_s",
  "moving",
  "moving_s",
  "ascent",
  "ascent_m",
  "test",
  "is_test",
  "gps",
  "places",
  "equipment",
  "gear",
  "equipment_categories",
  "equipment_sports",
  "bike",
  "segments",
  "routes",
  "seasons",
  "date",
  "year",
  "power",
  "watts",
  "hr",
  "heart_rate",
  "heartrate",
  "cadence",
  "speed",
  "pace",
  "alt",
  "altitude",
  "elevation",
  "temp",
  "temperature",
]);

function hasAttribute(ctx: ActivityQueryContext, attrName: string): boolean {
  const a = ctx.activity;
  switch (attrName.trim().toLowerCase()) {
    case "rpe":
      return a.rpe != null;
    case "weight":
    case "weight_kg":
      return a.weight_kg != null;
    case "zone":
    case "workout_zone":
      return a.workout_zone != null;
    case "workout":
    case "workout_code":
      return Boolean(a.workout_code?.trim());
    case "notes":
    case "notes_md":
      return Boolean(a.notes_md?.trim());
    case "keywords":
    case "tags":
      return (a.keywords?.length ?? 0) > 0;
    case "sub_sport":
    case "subsport":
      return Boolean(a.sub_sport);
    case "sport":
      return Boolean(a.sport);
    case "name":
    case "title":
      return Boolean(a.name.trim());
    case "device":
      return Boolean(a.device);
    case "distance":
    case "distance_m":
      return (a.distance_m ?? 0) > 0;
    case "duration":
    case "duration_s":
      return a.duration_s > 0;
    case "moving":
    case "moving_s":
      return a.moving_s > 0;
    case "ascent":
    case "ascent_m":
      return (a.ascent_m ?? 0) > 0;
    case "test":
    case "is_test":
      return a.is_test;
    case "gps":
      return ctx.streams.includes("gps");
    case "places":
      return a.places.length > 0;
    case "equipment":
    case "gear":
    case "equipment_categories":
    case "equipment_sports":
      return ctx.equipment.length > 0;
    case "bike":
      return ctx.equipment.some((e) => e.category === "bike");
    case "segments":
      return ctx.segmentNames.length > 0;
    case "routes":
      return ctx.routeNames.length > 0;
    case "seasons":
      return ctx.seasonNames.length > 1; // beyond the calendar year fallback
    case "date":
    case "year":
      return Boolean(ctx.date);
    default:
      return ctx.streams.includes(normStream(attrName));
  }
}

/** Checks whether a value (or a field name string) exists / is populated on `ctx`. */
function valueOrFieldExists(val: QVal, ctx: ActivityQueryContext): boolean {
  if (val === null || val === undefined) return false;
  if (Array.isArray(val)) return val.length > 0;
  if (typeof val === "string") {
    const trimmed = val.trim();
    if (!trimmed) return false;
    if (KNOWN_FIELD_NAMES.has(trimmed.toLowerCase())) {
      return hasAttribute(ctx, trimmed);
    }
    return true;
  }
  if (typeof val === "boolean") return val;
  if (typeof val === "number") return Number.isFinite(val);
  return true;
}

function evalExistsArg(arg: QVal, ctx: ActivityQueryContext): boolean {
  if (Array.isArray(arg)) return arg.every((item) => evalExistsArg(item, ctx));
  if (typeof arg === "string") return hasAttribute(ctx, arg);
  return valueOrFieldExists(arg, ctx);
}

function eqVal(a: QVal, b: QVal): boolean {
  if (typeof a === "string" && typeof b === "string") return a.toLowerCase() === b.toLowerCase();
  return a === b;
}

function makeMethod(obj: QVal, prop: string, ctx: ActivityQueryContext): QVal {
  if (prop.toLowerCase() === "exists") {
    return valueOrFieldExists(obj, ctx);
  }
  if (Array.isArray(obj)) {
    if (prop === "length" || prop === "len") return obj.length;
    if (prop === "includes" || prop === "contains") {
      return {
        __fn: (args) => {
          const needle = args[0];
          if (needle === undefined) return false;
          if (needle instanceof RegExp) return obj.some((x) => needle.test(String(x ?? "")));
          return obj.some((x) => eqVal(x, needle));
        },
      };
    }
    if (prop === "map") {
      return {
        __fn: (args, ctx, env) => {
          const fn = args[0];
          if (!isFn(fn)) return [];
          return obj.map((item, idx) => fn.__fn([item, idx], ctx, env));
        },
      };
    }
    if (prop === "filter") {
      return {
        __fn: (args, ctx, env) => {
          const fn = args[0];
          if (!isFn(fn)) return obj.filter(truthy);
          return obj.filter((item, idx) => truthy(fn.__fn([item, idx], ctx, env)));
        },
      };
    }
    if (prop === "some" || prop === "any") {
      return {
        __fn: (args, ctx, env) => {
          const fn = args[0];
          if (!fn) return obj.some(truthy);
          if (!isFn(fn)) return false;
          return obj.some((item, idx) => truthy(fn.__fn([item, idx], ctx, env)));
        },
      };
    }
    if (prop === "every" || prop === "all") {
      return {
        __fn: (args, ctx, env) => {
          const fn = args[0];
          if (!fn) return obj.every(truthy);
          if (!isFn(fn)) return false;
          return obj.every((item, idx) => truthy(fn.__fn([item, idx], ctx, env)));
        },
      };
    }
    return null;
  }
  if (typeof obj === "string") {
    if (prop === "length" || prop === "len") return obj.length;
    if (prop === "lower" || prop === "toLowerCase") return { __fn: () => obj.toLowerCase() };
    if (prop === "includes" || prop === "contains") {
      return { __fn: (args) => (args[0] === undefined ? false : matchesPattern(obj, args[0])) };
    }
    if (prop === "startsWith" || prop === "startswith") {
      return { __fn: (args) => obj.toLowerCase().startsWith(String(args[0] ?? "").toLowerCase()) };
    }
    if (prop === "endsWith" || prop === "endswith") {
      return { __fn: (args) => obj.toLowerCase().endsWith(String(args[0] ?? "").toLowerCase()) };
    }
    if (prop === "match") {
      return { __fn: (args) => (args[0] === undefined ? false : matchesPattern(obj, args[0])) };
    }
    return null;
  }
  if (obj instanceof RegExp) {
    if (prop === "test") {
      return { __fn: (args) => obj.test(String(args[0] ?? "")) };
    }
    return null;
  }
  return null;
}

function evalDataArg(arg: QVal, ctx: ActivityQueryContext): boolean {
  if (Array.isArray(arg)) return arg.every((x) => evalDataArg(x, ctx));
  if (arg instanceof RegExp) return ctx.streams.some((s) => arg.test(s));
  return ctx.streams.includes(normStream(String(arg ?? "")));
}

function resolveIdent(name: string, ctx: ActivityQueryContext, env: Env): QVal {
  if (name in env) return env[name];
  const a = ctx.activity;
  switch (name.toLowerCase()) {
    // Variables / collections
    case "data":
    case "streams": {
      // Acts as BOTH the stream list (e.g. `data.includes("power")`, `"power" in data`)
      // and callable `data("power")` / `data(["power", "hr"])` handled in call evaluation!
      return ctx.streams;
    }
    case "segments":
      return ctx.segmentNames;
    case "routes":
      return ctx.routeNames;
    case "seasons":
      return ctx.seasonNames;
    case "keywords":
    case "tags":
      return a.keywords ?? [];
    case "places":
      return a.places;
    case "equipment":
    case "gear":
      return ctx.equipment.map((e) => e.name);
    case "equipment_categories":
      return ctx.equipment.map((e) => e.category);
    case "equipment_sports":
      return ctx.equipment.map((e) => e.sport);
    case "bike":
      return ctx.equipment.find((e) => e.category === "bike")?.name ?? "";
    case "name":
    case "title":
      return a.name;
    case "notes":
    case "notes_md":
      return a.notes_md;
    case "workout":
    case "workout_code":
      return a.workout_code ?? "";
    case "sport":
      return a.sport;
    case "sub_sport":
    case "subsport":
      return a.sub_sport ?? "";
    case "device":
      return a.device ?? "";
    case "date":
      return ctx.date;
    case "year":
      return Number(ctx.year);
    case "rpe":
      return a.rpe;
    case "zone":
    case "workout_zone":
      return a.workout_zone;
    case "weight":
    case "weight_kg":
      return a.weight_kg;
    case "duration":
    case "duration_s":
      return a.duration_s;
    case "moving":
    case "moving_s":
      return a.moving_s;
    case "distance":
    case "distance_m":
      return a.distance_m ?? 0;
    case "ascent":
    case "ascent_m":
      return a.ascent_m ?? 0;
    case "is_test":
    case "test":
      return a.is_test;

    // Built-in functions
    case "contains":
    case "all":
      return {
        __fn: (args) => {
          if (args.length === 1 && Array.isArray(args[0])) return args[0].every(truthy);
          return args.every(truthy);
        },
      };
    case "contains_any":
    case "any":
      return {
        __fn: (args) => {
          if (args.length === 1 && Array.isArray(args[0])) return args[0].some(truthy);
          return args.some(truthy);
        },
      };
    case "none":
      return {
        __fn: (args) => {
          if (args.length === 1 && Array.isArray(args[0])) return !args[0].some(truthy);
          return !args.some(truthy);
        },
      };
    case "len":
      return {
        __fn: (args) => {
          const x = args[0];
          if (Array.isArray(x) || typeof x === "string") return x.length;
          return 0;
        },
      };
    case "boolean":
    case "bool":
      return { __fn: (args) => truthy(args[0] ?? false) };
    case "lower":
      return { __fn: (args) => String(args[0] ?? "").toLowerCase() };
    case "exists":
    case "attribute":
    case "attr":
      return {
        __fn: (args) => args.every((arg) => evalExistsArg(arg, ctx)),
      };
    case "exists_any":
      return {
        __fn: (args) => {
          const flat = args.length === 1 && Array.isArray(args[0]) ? args[0] : args;
          return flat.some((arg) => evalExistsArg(arg, ctx));
        },
      };
    case "has":
      return {
        __fn: (args) => {
          if (args.length === 2 && Array.isArray(args[0])) {
            return listMatchesOne(args[0].map(String), args[1]);
          }
          return args.every((arg) => evalExistsArg(arg, ctx));
        },
      };
    case "season":
      return { __fn: (args) => args.every((arg) => listMatchesOne(ctx.seasonNames, arg)) };
    case "segment":
      return { __fn: (args) => args.every((arg) => listMatchesOne(ctx.segmentNames, arg)) };
    case "route":
      return { __fn: (args) => args.every((arg) => listMatchesOne(ctx.routeNames, arg)) };
    case "keyword":
    case "tag":
      return { __fn: (args) => args.every((arg) => listMatchesOne(a.keywords ?? [], arg)) };
    case "place":
      return { __fn: (args) => args.every((arg) => listMatchesOne(a.places, arg)) };
    case "text":
      return {
        __fn: (args) => {
          const hay = [a.name, a.notes_md, a.workout_code ?? "", ...(a.keywords ?? []), ...a.places].join(" ");
          return args.every((arg) => matchesPattern(hay, arg));
        },
      };
    default:
      return null;
  }
}

/** Handles dual-use identifiers that act as both variables AND helper functions (e.g. `data("power")` vs `data.includes("power")`, `workout("5x10")` vs `workout.includes("5x10")`). */
function evalNamedCall(name: string, args: QVal[], ctx: ActivityQueryContext): QVal | undefined {
  const a = ctx.activity;
  switch (name.toLowerCase()) {
    case "data":
    case "streams":
      return args.every((arg) => evalDataArg(arg, ctx));
    case "workout":
    case "workout_code":
      return args.every((arg) => Boolean(a.workout_code) && matchesPattern(a.workout_code!, arg));
    case "sport":
      return args.every((arg) => matchesPattern(a.sport, arg));
    case "sub_sport":
    case "subsport":
      return args.every((arg) => Boolean(a.sub_sport) && matchesPattern(a.sub_sport!, arg));
    case "zone":
    case "workout_zone":
      return args.some((arg) => a.workout_zone !== null && Number(arg) === a.workout_zone);
    case "rpe":
      return args.some((arg) => a.rpe !== null && Math.round(a.rpe) === Number(arg));
    case "test":
    case "is_test":
      return a.is_test;
    case "segments":
      return args.every((arg) => listMatchesOne(ctx.segmentNames, arg));
    case "routes":
      return args.every((arg) => listMatchesOne(ctx.routeNames, arg));
    case "seasons":
      return args.every((arg) => listMatchesOne(ctx.seasonNames, arg));
    case "keywords":
    case "tags":
      return args.every((arg) => listMatchesOne(a.keywords ?? [], arg));
    case "equipment":
    case "gear":
      return args.every((arg) => listMatchesOne(ctx.equipment.map((e) => e.name), arg));
    default:
      return undefined;
  }
}

function evalExpr(expr: Expr, ctx: ActivityQueryContext, env: Env): QVal {
  switch (expr.type) {
    case "lit":
      return expr.value;
    case "ident":
      return resolveIdent(expr.name, ctx, env);
    case "array":
      return expr.items.map((x) => evalExpr(x, ctx, env));
    case "lambda":
      return {
        __fn: (args, c, outerEnv) => {
          const nextEnv: Env = { ...outerEnv };
          expr.params.forEach((p, i) => {
            nextEnv[p] = args[i] ?? null;
          });
          return evalExpr(expr.body, c, nextEnv);
        },
      };
    case "unary": {
      const v = evalExpr(expr.arg, ctx, env);
      if (expr.op === "!") return !truthy(v);
      return -Number(v ?? 0);
    }
    case "binary": {
      if (expr.op === "&&") return truthy(evalExpr(expr.left, ctx, env)) && truthy(evalExpr(expr.right, ctx, env));
      if (expr.op === "||") return truthy(evalExpr(expr.left, ctx, env)) || truthy(evalExpr(expr.right, ctx, env));
      if (expr.op === "^") return truthy(evalExpr(expr.left, ctx, env)) !== truthy(evalExpr(expr.right, ctx, env));

      const l = evalExpr(expr.left, ctx, env);
      const r = evalExpr(expr.right, ctx, env);
      switch (expr.op) {
        case "==": return eqVal(l, r);
        case "!=": return !eqVal(l, r);
        case "~=": return matchesPattern(String(l ?? ""), r);
        case "<": return l !== null && r !== null && Number(l) < Number(r);
        case "<=": return l !== null && r !== null && Number(l) <= Number(r);
        case ">": return l !== null && r !== null && Number(l) > Number(r);
        case ">=": return l !== null && r !== null && Number(l) >= Number(r);
        case "+": return typeof l === "string" || typeof r === "string" ? String(l ?? "") + String(r ?? "") : Number(l ?? 0) + Number(r ?? 0);
        case "-": return Number(l ?? 0) - Number(r ?? 0);
        case "*": return Number(l ?? 0) * Number(r ?? 0);
        case "/": {
          const d = Number(r ?? 0);
          return d === 0 ? 0 : Number(l ?? 0) / d;
        }
        case "in":
        case "not_in": {
          let found = false;
          if (Array.isArray(r)) {
            found = r.some((x) => (l instanceof RegExp ? l.test(String(x ?? "")) : eqVal(x, l)));
          } else if (typeof r === "string") {
            found = matchesPattern(r, l);
          }
          return expr.op === "in" ? found : !found;
        }
        default:
          return false;
      }
    }
    case "member": {
      if (
        expr.prop.toLowerCase() === "exists" &&
        expr.obj.type === "ident" &&
        !(expr.obj.name in env) &&
        KNOWN_FIELD_NAMES.has(expr.obj.name.toLowerCase())
      ) {
        return hasAttribute(ctx, expr.obj.name);
      }
      const obj = evalExpr(expr.obj, ctx, env);
      return makeMethod(obj, expr.prop, ctx);
    }
    case "index": {
      const obj = evalExpr(expr.obj, ctx, env);
      const idx = Number(evalExpr(expr.idx, ctx, env));
      if (Array.isArray(obj) && Number.isInteger(idx)) {
        const norm = idx < 0 ? obj.length + idx : idx;
        return obj[norm] ?? null;
      }
      return null;
    }
    case "call": {
      const args = expr.args.map((a) => evalExpr(a, ctx, env));
      if (expr.callee.type === "ident" && !(expr.callee.name in env)) {
        const dual = evalNamedCall(expr.callee.name, args, ctx);
        if (dual !== undefined) return dual;
      }
      if (
        expr.callee.type === "member" &&
        expr.callee.prop.toLowerCase() === "exists" &&
        args.length === 0
      ) {
        return evalExpr(expr.callee, ctx, env);
      }
      const callee = evalExpr(expr.callee, ctx, env);
      if (!isFn(callee)) {
        throw new QuerySyntaxError(
          `Not a callable function at position ${expr.pos}`,
          expr.pos,
        );
      }
      return callee.__fn(args, ctx, env);
    }
  }
}

export interface CompiledActivityQuery {
  source: string;
  test: (ctx: ActivityQueryContext) => boolean;
}

export function compileActivityQuery(
  raw: string,
): { ok: true; query: CompiledActivityQuery } | { ok: false; error: string; pos: number } {
  const source = stripQueryPrefix(raw);
  if (!source) {
    return { ok: true, query: { source: "", test: () => true } };
  }
  try {
    const tokens = tokenize(source);
    const ast = new Parser(tokens).parse();
    return {
      ok: true,
      query: {
        source,
        test: (ctx) => {
          try {
            return truthy(evalExpr(ast, ctx, {}));
          } catch {
            return false;
          }
        },
      },
    };
  } catch (e) {
    if (e instanceof QuerySyntaxError) {
      return { ok: false, error: e.message, pos: e.pos };
    }
    return { ok: false, error: String(e), pos: 0 };
  }
}

// ── Composable dropdown filter clauses (AND / OR / XOR + NOT) ────────────────

export interface FilterClause {
  id: string;
  op: CombineOp;
  negate: boolean;
  expr: string;
  test: (ctx: ActivityQueryContext) => boolean;
}

/** Evaluates a sequence of active clauses left-to-right with per-clause AND / OR / XOR and NOT. */
export function evaluateFilterClauses(clauses: FilterClause[], ctx: ActivityQueryContext): boolean {
  if (clauses.length === 0) return true;
  let acc = false;
  for (let i = 0; i < clauses.length; i++) {
    const c = clauses[i];
    const raw = c.test(ctx);
    const val = c.negate ? !raw : raw;
    if (i === 0) {
      acc = val;
    } else if (c.op === "and") {
      acc = acc && val;
    } else if (c.op === "or") {
      acc = acc || val;
    } else {
      acc = acc !== val;
    }
  }
  return acc;
}

/** Serialises active sidebar filter clauses into a ready-to-edit `= ...` expression string. */
export function clausesToExpression(clauses: FilterClause[]): string {
  if (clauses.length === 0) return "";
  const parts: string[] = [];
  clauses.forEach((c, i) => {
    const term = c.negate ? `!${c.expr}` : c.expr;
    if (i === 0) {
      parts.push(term);
    } else {
      const sym = c.op === "and" ? "&&" : c.op === "or" ? "||" : "^";
      parts.push(`${sym} ${term}`);
    }
  });
  return `> ${parts.join(" ")}`;
}
