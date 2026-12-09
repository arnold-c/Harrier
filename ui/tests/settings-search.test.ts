import { describe, expect, it } from "vitest";
import { filterSections, matches } from "../src/lib/settings-search";

describe("matches", () => {
  it("needs every word, in any order and case", () => {
    expect(matches("Weeks start on Monday", "start week")).toBe(true);
    expect(matches("Weeks start on Monday", "sunday")).toBe(false);
    expect(matches("anything", "  ")).toBe(true);
  });
});

function root(): HTMLElement {
  const el = document.createElement("div");
  el.innerHTML = `
    <section data-section id="general">
      <h3>General</h3>
      <div class="fields">
        <label id="units">Units <select><option>Metric</option><option>Imperial</option></select></label>
        <label id="zoom" title="Scales everything">Zoom</label>
      </div>
    </section>
    <section data-section id="maps">
      <h3>Maps</h3>
      <p>A MapLibre style URL from a hosted provider such as MapTiler.</p>
      <div class="fields"><label id="style">Style URL</label><label id="key">API key</label></div>
    </section>
    <section data-section id="keys">
      <h3>Keyboard shortcuts</h3>
      <table>
        <tbody><tr id="go"><th>Go</th></tr><tr id="search"><td>Search…</td></tr><tr id="tab"><td>Next tab</td></tr></tbody>
        <tbody><tr id="view"><th>View</th></tr><tr id="zoom-in"><td>Zoom in</td></tr></tbody>
      </table>
      <div class="modal"><div class="fields"><label id="nested">Zoom</label></div></div>
    </section>`;
  return el;
}

const shown = (el: HTMLElement, id: string) => !el.querySelector<HTMLElement>(`#${id}`)!.hidden;

describe("filterSections", () => {
  it("shows only matching rows of a section", () => {
    const el = root();
    expect(filterSections(el, "zoom")).toBe(2);
    expect(shown(el, "general")).toBe(true);
    expect(shown(el, "zoom")).toBe(true);
    expect(shown(el, "units")).toBe(false);
    expect(shown(el, "maps")).toBe(false);
    // A table keeps the group heading of a matching row.
    expect(shown(el, "zoom-in")).toBe(true);
    expect(shown(el, "view")).toBe(true);
    expect(shown(el, "go")).toBe(false);
    expect(shown(el, "search")).toBe(false);
  });

  it("finds settings by their options and tooltips", () => {
    const el = root();
    filterSections(el, "imperial");
    expect(shown(el, "units")).toBe(true);
    filterSections(el, "scales");
    expect(shown(el, "zoom")).toBe(true);
    expect(shown(el, "units")).toBe(false);
  });

  it("shows a whole section when its heading or only its description matches", () => {
    const el = root();
    filterSections(el, "maps");
    expect(shown(el, "style")).toBe(true);
    expect(shown(el, "key")).toBe(true);
    filterSections(el, "maptiler");
    expect(shown(el, "maps")).toBe(true);
    expect(shown(el, "style")).toBe(true);
  });

  it("shows everything again for an empty query", () => {
    const el = root();
    filterSections(el, "zoom");
    expect(filterSections(el, "")).toBe(3);
    expect(["units", "maps", "go", "search"].every((id) => shown(el, id))).toBe(true);
  });
});
