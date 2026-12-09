// Searching the Settings dialog. Each `[data-section]` is a settings
// section; its items are the rows of its forms and tables. A section whose
// heading (or only its description) matches shows whole; otherwise only its
// matching items show. Works on the rendered DOM, so every setting is found
// without a separate index to keep up to date.

/** Lowercase words of a query. */
export function queryWords(query: string): string[] {
  return query.toLowerCase().split(/\s+/).filter(Boolean);
}

/** True when every word of `query` appears in `text`, ignoring case. */
export function matches(text: string, query: string): boolean {
  const t = text.toLowerCase();
  return queryWords(query).every((w) => t.includes(w));
}

/** Form rows and table rows, the units a search shows or hides. */
const ITEMS = ".form > *, .fields > *, tbody > tr";

/** An element's text with its tooltips, which often name the setting. */
function textOf(el: Element): string {
  const titles = [el, ...el.querySelectorAll("[title]")].map((e) => e.getAttribute("title") ?? "");
  return `${el.textContent ?? ""} ${titles.join(" ")}`;
}

const isHeaderRow = (el: Element) => el.matches("tr") && el.querySelector("th") !== null && el.querySelector("td") === null;

/** Shows the whole section, or only its matching items. */
function filterSection(section: HTMLElement, query: string): boolean {
  // Items of dialogs opened from the section are not settings rows.
  const items = [...section.querySelectorAll<HTMLElement>(ITEMS)].filter((i) => !i.closest(".modal"));
  const show = (i: HTMLElement, on: boolean) => (i.hidden = !on);
  if (!queryWords(query).length) {
    items.forEach((i) => show(i, true));
    return true;
  }
  if (!matches(textOf(section), query)) return false;
  const heading = section.querySelector("h3")?.textContent ?? "";
  const hits = items.filter((i) => !isHeaderRow(i) && matches(textOf(i), query));
  if (matches(heading, query) || hits.length === 0) {
    items.forEach((i) => show(i, true));
    return true;
  }
  for (const i of items) show(i, hits.includes(i));
  // A table's group heading stays with any of its rows that show.
  for (const row of items.filter(isHeaderRow)) {
    show(row, [...row.parentElement!.children].some((r) => r !== row && hits.includes(r as HTMLElement)));
  }
  return true;
}

/** Filters the sections in `root` by `query`; returns how many show. */
export function filterSections(root: HTMLElement, query: string): number {
  let shown = 0;
  for (const section of root.querySelectorAll<HTMLElement>("[data-section]")) {
    const on = filterSection(section, query);
    section.hidden = !on;
    if (on) shown++;
  }
  return shown;
}

const HIGHLIGHT = "settings-search";

type HighlightRegistry = { set(name: string, h: unknown): void; delete(name: string): void };

function highlights(): HighlightRegistry | null {
  const css = (globalThis as { CSS?: { highlights?: HighlightRegistry } }).CSS;
  return css?.highlights && typeof Highlight !== "undefined" ? css.highlights : null;
}

/** Marks the query's words in the shown text of `root` (where supported). */
export function highlightMatches(root: HTMLElement, query: string): void {
  const registry = highlights();
  if (!registry) return;
  const words = queryWords(query);
  if (!words.length) return registry.delete(HIGHLIGHT);
  const ranges: Range[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walker.nextNode(); n; n = walker.nextNode()) {
    if (n.parentElement?.closest("[hidden], .modal, option, script, style")) continue;
    const text = (n.textContent ?? "").toLowerCase();
    for (const w of words) {
      for (let i = text.indexOf(w); i >= 0; i = text.indexOf(w, i + w.length)) {
        const r = document.createRange();
        r.setStart(n, i);
        r.setEnd(n, i + w.length);
        ranges.push(r);
      }
    }
  }
  registry.set(HIGHLIGHT, new Highlight(...ranges));
}

export function clearHighlights(): void {
  highlights()?.delete(HIGHLIGHT);
}
