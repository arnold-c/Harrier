import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";

const D3_UMD = fileURLToPath(new URL("../node_modules/d3/dist/d3.min.js", import.meta.url));

/**
 * `virtual:d3-source`: d3's UMD build as a string, inlined into chart
 * frames. A virtual module rather than an aliased `?raw` import of the
 * file: the dev server's dependency optimiser pre-bundled that import, so
 * in `just dev` it gave the d3 module instead of its text.
 */
function d3Source(): Plugin {
  const id = "\0virtual:d3-source";
  return {
    name: "harrier-d3-source",
    resolveId: (source) => (source === "virtual:d3-source" ? id : undefined),
    load: (loaded) => (loaded === id ? `export default ${JSON.stringify(readFileSync(D3_UMD, "utf8"))};` : undefined),
  };
}

const TAURI_CORE = "@tauri-apps/api/core";
const ATHLETE_INVOKE = fileURLToPath(new URL("./src/api/tauri-core.ts", import.meta.url));

/**
 * Points every module's `@tauri-apps/api/core` at src/api/tauri-core.ts,
 * whose `invoke` sends the window's athlete with each command, but for
 * that module's own import of the real one. The generated bindings import
 * `invoke` from there, and Tauri makes its internal `invoke` read-only, so
 * this is where commands can be given a header.
 */
function athleteInvoke(): Plugin {
  return {
    name: "harrier-athlete-invoke",
    enforce: "pre",
    resolveId: (source, importer) =>
      source === TAURI_CORE && importer !== undefined && !importer.startsWith(ATHLETE_INVOKE) ? ATHLETE_INVOKE : undefined,
  };
}

// Tauri serves the dev build on a fixed port and loads ui/dist in release.
export default defineConfig({
  plugins: [athleteInvoke(), svelte(), d3Source()],
  resolve: process.env.VITEST ? { conditions: ["browser"] } : undefined,
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "safari16", outDir: "dist", emptyOutDir: true, chunkSizeWarningLimit: 4000 },
  test: {
    environment: "jsdom",
    include: ["tests/**/*.test.ts"],
  },
});
