import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

// Tauri serves the dev build on a fixed port and loads ui/dist in release.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "safari16", outDir: "dist", emptyOutDir: true, chunkSizeWarningLimit: 4000 },
  test: {
    environment: "jsdom",
    include: ["tests/**/*.test.ts"],
  },
});
