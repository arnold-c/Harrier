import { describe, expect, it } from "vitest";
import d3Source from "virtual:d3-source";
import { BOOTSTRAP, checkRequests, isRange, parsePluginMessage, srcdoc } from "../src/plugins/bridge";

describe("plugin bridge", () => {
  const manifest = { requests: ["metric-series", "pmc"] };

  it("accepts declared request kinds only", () => {
    expect(checkRequests(manifest, [{ kind: "metric-series", metric: "load" }])).toEqual([{ kind: "metric-series", metric: "load" }]);
    expect(checkRequests(manifest, [{ kind: "streams", activity: 1, channels: [] }])).toBe("the manifest does not declare streams");
    expect(checkRequests(manifest, [{ kind: "drop-tables" }])).toBe("unknown request kind drop-tables");
    expect(checkRequests(manifest, "nope")).toBe("requests must be a list");
    expect(checkRequests(manifest, [null])).toBe("each request needs a kind");
  });

  it("ignores malformed messages", () => {
    expect(parsePluginMessage(null)).toBeNull();
    expect(parsePluginMessage({ type: "requests" })).toBeNull();
    expect(parsePluginMessage({ type: "evil" })).toBeNull();
    expect(parsePluginMessage({ type: "requests", id: 3, requests: [] })).toEqual({ type: "requests", id: 3, requests: [] });
  });

  it("validates ranges", () => {
    expect(isRange([1, 2])).toBe(true);
    expect(isRange(null)).toBe(true);
    expect(isRange([1, "2"])).toBe(false);
  });

  it("inlines d3 as text", () => {
    expect(typeof d3Source).toBe("string");
    expect(d3Source).toContain("https://d3js.org");
    expect(srcdoc("", d3Source)).toContain("https://d3js.org");
    // Axes look like the built-in charts'.
    expect(srcdoc("color-scheme:light dark", "")).toContain(".tick text{fill:var(--muted)");
  });

  it("builds a document that blocks the network", () => {
    const doc = srcdoc("--fg:#000", "var d3 = {}; </script><script>alert(1)");
    expect(doc).toContain("default-src 'none'");
    expect(doc).not.toContain("connect-src");
    expect(doc).not.toContain("</script><script>alert(1)");
    expect(BOOTSTRAP).toContain("parent.postMessage");
    // The bootstrap is code in a string; make sure it at least parses.
    expect(() => new Function(BOOTSTRAP)).not.toThrow();
  });
});
