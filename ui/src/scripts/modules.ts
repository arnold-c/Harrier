// Resolves a chart script's imports into modules a sandboxed frame can
// load. Frames load code from blob URLs, which cannot resolve "./lib/x.js"
// and have no network, so Harrier resolves imports itself: files of the
// scripts folder by relative path, package names through imports.json, and
// "d3", built in. Each module's import specifiers become tokens the frame
// swaps for the blob URLs of the modules they name (`linkModules` in
// runtime.js), so modules come dependencies first and cycles are refused.

// The asm.js build: the app's CSP does not allow WebAssembly, and this
// build needs no initialising.
import { parse } from "es-module-lexer/js";
import type { Fault, FrameModule } from "../plugins/bridge";
import { D3_TOKEN } from "./runtime.js";

export type { Fault, FrameModule };

export const IMPORTS_FILE = "imports.json";

/** A failure to resolve, with the files read so far (a fix to any of them may help). */
export class ModuleError extends Error {
  constructor(
    readonly fault: Fault,
    readonly files: string[],
  ) {
    super(`${fault.file}:${fault.line}:${fault.column}: ${fault.message}`);
  }
}

export type Bundle = {
  /** Dependencies first; the chart's own module last. */
  modules: FrameModule[];
  /** Every file the chart depends on, imports.json included when used. */
  files: string[];
};

/** Packages Harrier provides, by import name. */
const BUILTINS: Record<string, string> = { d3: D3_TOKEN };

/** Line and column (from 1) of a character offset. */
function location(source: string, index: number): { line: number; column: number } {
  const before = source.slice(0, index);
  return { line: before.split("\n").length, column: index - before.lastIndexOf("\n") };
}

/** A path inside the folder, or null if `parts` climb out of it. */
function normalise(parts: string[]): string | null {
  const out: string[] = [];
  for (const p of parts) {
    if (p === "" || p === ".") continue;
    if (p === "..") {
      if (out.length === 0) return null;
      out.pop();
    } else out.push(p);
  }
  return out.join("/");
}

/** The file an `imports.json` entry names, relative to the folder. */
function mapped(map: Record<string, string>, name: string): string | undefined {
  if (name in map) return map[name];
  // Import-map style folders: "lib/" maps "lib/x.js".
  const prefix = Object.keys(map)
    .filter((k) => k.endsWith("/") && name.startsWith(k))
    .sort((a, b) => b.length - a.length)[0];
  return prefix === undefined ? undefined : map[prefix] + name.slice(prefix.length);
}

/** Reads imports.json's text: `{ "name": "./file.js" }`, or an import map's `{ "imports": { ... } }`. */
export function parseImportMap(text: string): Record<string, string> {
  const json: unknown = JSON.parse(text);
  const map = json && typeof json === "object" && "imports" in json ? (json as { imports: unknown }).imports : json;
  if (!map || typeof map !== "object" || Array.isArray(map)) throw new Error('should be { "package": "./file.js" }');
  return Object.fromEntries(Object.entries(map).filter((e): e is [string, string] => typeof e[1] === "string"));
}

/**
 * Resolves the chart `entry` (a path in the folder) and every module it
 * imports. `read` gives a file's text by path and rejects for a missing
 * file; imports.json is read only when a package is imported.
 */
export async function bundle(entry: string, read: (path: string) => Promise<string>): Promise<Bundle> {
  const files: string[] = [];
  const tokens = new Map<string, string>();
  const done = new Map<string, FrameModule>();
  const order: FrameModule[] = [];
  let importMap: Record<string, string> | null = null;

  const fail = (file: string, source: string, index: number, message: string): never => {
    throw new ModuleError({ file, ...location(source, index), message }, [...files]);
  };

  async function packages(): Promise<Record<string, string>> {
    if (importMap) return importMap;
    files.push(IMPORTS_FILE);
    let text: string;
    try {
      text = await read(IMPORTS_FILE);
    } catch {
      return (importMap = {});
    }
    try {
      return (importMap = parseImportMap(text));
    } catch (e) {
      const message = `imports.json: ${e instanceof Error ? e.message : e}`;
      throw new ModuleError({ file: IMPORTS_FILE, line: 1, column: 1, message }, [...files]);
    }
  }

  /**
   * Loads what `spec` names, imported at offset `at` of `from`, and
   * returns its token. `chain` is the importers down to `from`.
   */
  async function resolve(spec: string, from: string, source: string, at: number, chain: string[]): Promise<string> {
    if (spec in BUILTINS) return BUILTINS[spec];
    let path: string | null;
    if (spec.startsWith("./") || spec.startsWith("../")) {
      path = normalise([...from.split("/").slice(0, -1), ...spec.split("/")]);
      if (path === null) return fail(from, source, at, `"${spec}" is outside the scripts folder`);
    } else if (spec.startsWith("/") || /^[a-z][a-z0-9+.-]*:/i.test(spec)) {
      return fail(from, source, at, `cannot import "${spec}": charts load files of the scripts folder only, not URLs or absolute paths`);
    } else {
      const target = mapped(await packages(), spec);
      if (target === undefined) {
        return fail(from, source, at, `cannot find package "${spec}": add it to imports.json, e.g. { "${spec}": "./vendor/${spec}.js" }`);
      }
      path = normalise(target.split("/"));
      if (path === null) return fail(from, source, at, `imports.json maps "${spec}" outside the scripts folder`);
    }
    if (!/\.m?js$/.test(path)) return fail(from, source, at, `cannot import "${spec}": modules are .js or .mjs files`);
    if (chain.includes(path)) return fail(from, source, at, `import cycle: ${[...chain, path].join(" → ")}`);
    await load(path, chain, { from, source, at });
    return tokens.get(path)!;
  }

  /** Loads a module and what it imports; `by` is where it was imported, for errors. */
  async function load(path: string, chain: string[], by?: { from: string; source: string; at: number }): Promise<void> {
    if (done.has(path)) return;
    if (!tokens.has(path)) tokens.set(path, `__harrier_module_${tokens.size}__`);
    files.push(path);
    let source: string;
    try {
      source = await read(path);
    } catch {
      return by ? fail(by.from, by.source, by.at, `cannot read ${path}`) : fail(path, "", 0, `cannot read ${path}`);
    }
    let imports: ReturnType<typeof parse>[0];
    try {
      imports = parse(source, path)[0];
    } catch (e) {
      const at = (e as { idx?: number }).idx ?? 0;
      return fail(path, source, at, `syntax error${e instanceof Error ? `: ${e.message.split("\n")[0]}` : ""}`);
    }
    const tokenised: { s: number; e: number; text: string }[] = [];
    for (const im of imports) {
      if (im.d === -2) continue; // import.meta
      if (im.n === undefined) {
        if (im.d >= 0) fail(path, source, im.s, "import() needs a quoted file name here, so Harrier can find it");
        continue;
      }
      const token = await resolve(im.n, path, source, im.s, [...chain, path]);
      const quoted = /^['"`]/.test(source.slice(im.s, im.e));
      tokenised.push({ s: im.s, e: im.e, text: quoted ? JSON.stringify(token) : token });
    }
    // Replace from the end so earlier offsets stay right.
    let out = source;
    for (const t of tokenised.reverse()) out = out.slice(0, t.s) + t.text + out.slice(t.e);
    const module = { token: tokens.get(path)!, path, source: out };
    done.set(path, module);
    order.push(module);
  }

  await load(entry, []);
  return { modules: order, files: [...new Set(files)] };
}

/**
 * Every file of the scripts folder the charts `names` load, for a page
 * bundle to carry: their own files, the modules they import and
 * imports.json when they use it. A chart that does not resolve brings what
 * was read before it failed; files that could not be read are left out.
 */
export async function chartFiles(names: string[], read: (path: string) => Promise<string>): Promise<string[]> {
  const readable = new Set<string>();
  const tracked = async (path: string) => {
    const text = await read(path);
    readable.add(path);
    return text;
  };
  const files = new Set<string>();
  for (const name of names) {
    let found: string[];
    try {
      found = (await bundle(`${name}.js`, tracked)).files;
    } catch (e) {
      if (!(e instanceof ModuleError)) throw e;
      found = e.files;
    }
    found.filter((f) => readable.has(f)).forEach((f) => files.add(f));
  }
  return [...files].sort();
}
