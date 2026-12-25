import { describe, expect, it } from "vitest";
import { ModuleError, bundle, chartFiles, parseImportMap } from "../src/scripts/modules";

/** A scripts folder in memory; reading a missing file rejects, like the app. */
function folder(files: Record<string, string>) {
  const reads: string[] = [];
  const read = async (path: string) => {
    reads.push(path);
    if (!(path in files)) throw new Error(`no ${path}`);
    return files[path];
  };
  return { read, reads };
}

async function fault(files: Record<string, string>, entry = "chart.js") {
  try {
    await bundle(entry, folder(files).read);
  } catch (e) {
    if (e instanceof ModuleError) return e.fault;
    throw e;
  }
  throw new Error("expected a ModuleError");
}

describe("chart script imports", () => {
  it("resolves relative files and packages, dependencies first, imports tokenised", async () => {
    const { read } = folder({
      "chart.js": [
        'import { kmh } from "./lib/units.js";',
        'import * as aq from "arquero";',
        'import * as d3 from "d3";',
        "const lazy = () => import('./lib/later.js');",
        "export default { kmh, aq, d3, lazy, url: import.meta.url };",
      ].join("\n"),
      "lib/units.js": 'import { K } from "../lib/consts.js";\nexport const kmh = (v) => v * K;',
      "lib/consts.js": "export const K = 3.6;",
      "lib/later.js": "export const later = 1;",
      "imports.json": '{ "imports": { "arquero": "./vendor/arquero.js" } }',
      "vendor/arquero.js": "export const table = () => 1;",
    });
    const b = await bundle("chart.js", read);
    const paths = b.modules.map((m) => m.path);
    expect(paths).toEqual(["lib/consts.js", "lib/units.js", "vendor/arquero.js", "lib/later.js", "chart.js"]);
    expect(new Set(b.files)).toEqual(new Set([...paths, "imports.json"]));
    const token = (path: string) => b.modules.find((m) => m.path === path)!.token;
    const chart = b.modules.at(-1)!.source;
    expect(chart).toContain(`from "${token("lib/units.js")}"`);
    expect(chart).toContain(`from "${token("vendor/arquero.js")}"`);
    expect(chart).toContain('from "__harrier_module_d3__"');
    expect(chart).toContain(`import("${token("lib/later.js")}")`);
    expect(chart).toContain("import.meta.url");
    expect(b.modules[1].source).toContain(`from "${token("lib/consts.js")}"`);
  });

  it("shares a module imported twice", async () => {
    const { read, reads } = folder({
      "chart.js": 'import "./a.js";\nimport "./b.js";',
      "a.js": 'import "./lib/shared.js";',
      "b.js": 'import "./lib/shared.js";',
      "lib/shared.js": "export const x = 1;",
    });
    const b = await bundle("chart.js", read);
    expect(b.modules.map((m) => m.path)).toEqual(["lib/shared.js", "a.js", "b.js", "chart.js"]);
    expect(reads.filter((p) => p === "lib/shared.js")).toHaveLength(1);
    // No package imported, so imports.json is not needed.
    expect(reads).not.toContain("imports.json");
  });

  it("says where an import cannot be resolved", async () => {
    expect(await fault({ "chart.js": 'const a = 1;\nimport { x } from "./lib/missing.js";' })).toMatchObject({
      file: "chart.js",
      line: 2,
      message: "cannot read lib/missing.js",
    });
    expect(await fault({ "chart.js": 'import * as aq from "arquero";' })).toMatchObject({
      file: "chart.js",
      line: 1,
      message: expect.stringContaining('add it to imports.json, e.g. { "arquero": "./vendor/arquero.js" }'),
    });
    expect(await fault({ "chart.js": 'import x from "https://esm.sh/arquero";' })).toMatchObject({
      message: expect.stringContaining("not URLs or absolute paths"),
    });
    expect(await fault({ "chart.js": 'import x from "../../secret.js";' })).toMatchObject({ message: expect.stringContaining("outside the scripts folder") });
    expect(await fault({ "chart.js": 'import x from "./data.json";' })).toMatchObject({ message: expect.stringContaining(".js or .mjs") });
    expect(await fault({ "chart.js": "const name = 'a.js';\nimport(name);" })).toMatchObject({ line: 2, message: expect.stringContaining("quoted file name") });
    expect(await fault({ "chart.js": 'import "./a.js";', "a.js": 'import "./chart.js";' })).toMatchObject({
      file: "a.js",
      message: "import cycle: chart.js → a.js → chart.js",
    });
    expect(await fault({ "chart.js": 'import "x";', "imports.json": "{ nope" })).toMatchObject({ file: "imports.json" });
    expect(await fault({ "chart.js": "export default { draw() { ( }" })).toMatchObject({ file: "chart.js", message: expect.stringContaining("syntax error") });
  });

  it("reads plain and import-map style imports.json, with folder prefixes", async () => {
    expect(parseImportMap('{ "a": "./a.js", "n": 3 }')).toEqual({ a: "./a.js" });
    expect(parseImportMap('{ "imports": { "lib/": "./vendor/lib/" } }')).toEqual({ "lib/": "./vendor/lib/" });
    expect(() => parseImportMap("[]")).toThrow();
    const { read } = folder({
      "chart.js": 'import { f } from "stats/median.js";',
      "imports.json": '{ "stats/": "./vendor/stats/" }',
      "vendor/stats/median.js": "export const f = 1;",
    });
    expect((await bundle("chart.js", read)).modules.map((m) => m.path)).toEqual(["vendor/stats/median.js", "chart.js"]);
  });

  it("lists the files a page's charts load, for its bundle", async () => {
    const { read } = folder({
      "pace.js": 'import { f } from "./lib/fmt.js";\nimport * as aq from "arquero";',
      "lib/fmt.js": "export const f = 1;",
      "imports.json": '{ "arquero": "./vendor/arquero.js" }',
      "vendor/arquero.js": "export const table = 1;",
      "hr.js": 'import * as d3 from "d3";\nimport { g } from "./lib/gone.js";',
    });
    // hr.js imports a file that is missing: it still brings itself.
    expect(await chartFiles(["pace", "hr"], read)).toEqual(["hr.js", "imports.json", "lib/fmt.js", "pace.js", "vendor/arquero.js"]);
    // A package with no imports.json to map it: the missing file is left out.
    expect(await chartFiles(["solo"], folder({ "solo.js": 'import "pkg";' }).read)).toEqual(["solo.js"]);
  });
});
