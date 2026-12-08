// Notes are stored as plain Markdown and rendered with markdown-it. Raw HTML
// is disabled, so notes cannot inject markup.

import MarkdownIt from "markdown-it";

const md = new MarkdownIt({ html: false, linkify: true, breaks: true });

export function renderMarkdown(text: string): string {
  return md.render(text);
}

/** Calls `fn` once `ms` have passed without another call. */
export function debounce<A extends unknown[]>(fn: (...args: A) => void, ms: number): ((...args: A) => void) & { flush(): void } {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let last: A | null = null;
  const wrapped = (...args: A) => {
    last = args;
    clearTimeout(timer);
    timer = setTimeout(() => {
      last = null;
      fn(...args);
    }, ms);
  };
  wrapped.flush = () => {
    clearTimeout(timer);
    if (last) {
      const args = last;
      last = null;
      fn(...args);
    }
  };
  return wrapped;
}
