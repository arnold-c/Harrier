// A suggestion list under a text input, fuzzy-matched as you type. Plain
// DOM, so Svelte views use it as an action (`use:autocomplete`) and
// built-in charts call it directly. The list lives on <body>, so tiles that
// clip their content do not hide it.

import { fuzzyFilter } from "./fuzzy";

export type AutocompleteOptions = {
  /** Candidates, read on focus; best first, as shown for an empty input. */
  source: () => string[] | Promise<string[]>;
  /** Called with a chosen suggestion, after the input shows it. */
  onpick?: (value: string) => void;
  limit?: number;
};

export type Autocomplete = { update(options: AutocompleteOptions): void; destroy(): void };

export function autocomplete(input: HTMLInputElement, options: AutocompleteOptions): Autocomplete {
  let opts = options;
  let candidates: string[] = [];
  let shown: string[] = [];
  let active = -1;

  const list = document.createElement("ul");
  list.className = "autocomplete";
  list.setAttribute("role", "listbox");
  list.hidden = true;
  document.body.append(list);
  input.setAttribute("autocomplete", "off");

  function close() {
    list.hidden = true;
    active = -1;
  }

  function highlight(i: number) {
    active = i;
    [...list.children].forEach((li, k) => li.classList.toggle("active", k === i));
    list.children[i]?.scrollIntoView?.({ block: "nearest" });
  }

  function pick(i: number) {
    const value = shown[i];
    if (value === undefined) return;
    input.value = value;
    close();
    opts.onpick?.(value);
  }

  function render() {
    const query = input.value.trim();
    shown = fuzzyFilter(query, candidates, opts.limit ?? 8).filter((s) => s !== query);
    list.replaceChildren(
      ...shown.map((s, i) => {
        const li = document.createElement("li");
        li.textContent = s;
        li.setAttribute("role", "option");
        // Before the input's blur closes the list.
        li.onmousedown = (e) => {
          e.preventDefault();
          pick(i);
        };
        return li;
      }),
    );
    active = -1;
    list.hidden = shown.length === 0 || document.activeElement !== input;
    if (!list.hidden) {
      const r = input.getBoundingClientRect();
      list.style.left = `${r.left}px`;
      list.style.top = `${r.bottom + 2}px`;
      list.style.minWidth = `${r.width}px`;
    }
  }

  async function onfocus() {
    candidates = await opts.source();
    render();
  }

  function onkeydown(e: KeyboardEvent) {
    if (list.hidden) {
      if (e.key === "ArrowDown") render();
      return;
    }
    if (e.key === "ArrowDown") highlight(Math.min(shown.length - 1, active + 1));
    else if (e.key === "ArrowUp") highlight(Math.max(-1, active - 1));
    else if (e.key === "Enter" && active >= 0) pick(active);
    else if (e.key === "Escape") close();
    else return;
    e.preventDefault();
  }

  input.addEventListener("focus", onfocus);
  input.addEventListener("input", render);
  input.addEventListener("keydown", onkeydown);
  input.addEventListener("blur", close);
  // The list is placed once; scrolling anything would leave it behind.
  window.addEventListener("scroll", close, true);

  return {
    update(next) {
      opts = next;
    },
    destroy() {
      input.removeEventListener("focus", onfocus);
      input.removeEventListener("input", render);
      input.removeEventListener("keydown", onkeydown);
      input.removeEventListener("blur", close);
      window.removeEventListener("scroll", close, true);
      list.remove();
    },
  };
}
