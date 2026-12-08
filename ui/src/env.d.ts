/// <reference types="svelte" />
/// <reference types="vite/client" />

/** d3's UMD build as text; see vite.config.ts. */
declare module "virtual:d3-source" {
  const source: string;
  export default source;
}
