// List selection with the usual modifier keys: a plain click selects only
// the item, shift-click selects every item between the anchor (the last
// item plainly or additively clicked) and this one inclusive, and cmd/ctrl
// click adds or removes the item. Checkbox lists toggle one box, or with
// shift set every box from the last one clicked to this one alike.

export type Modifiers = { shift: boolean; additive: boolean };

export type Selection = { chosen: string[]; anchor: string | null };

/** The modifiers of a mouse event; cmd on macOS and ctrl elsewhere add. */
export function modifiersOf(e: { shiftKey: boolean; metaKey: boolean; ctrlKey: boolean }): Modifiers {
  return { shift: e.shiftKey, additive: e.metaKey || e.ctrlKey };
}

/**
 * The selection after clicking `key` in the ordered list `keys`. Shift-click
 * with cmd/ctrl adds the range to the selection; shift-click with no anchor
 * in `keys` acts as a plain click.
 */
export function clickSelect(sel: Selection, keys: string[], key: string, mods: Modifiers): Selection {
  const range = mods.shift ? span(keys, sel.anchor, key) : null;
  if (range) {
    const kept = mods.additive ? sel.chosen.filter((k) => !range.includes(k)) : [];
    return { chosen: [...kept, ...range], anchor: sel.anchor };
  }
  if (mods.additive) {
    const chosen = sel.chosen.includes(key) ? sel.chosen.filter((k) => k !== key) : [...sel.chosen, key];
    return { chosen, anchor: key };
  }
  return { chosen: [key], anchor: key };
}

/**
 * The boxes a checkbox click in the ordered list `keys` sets to the clicked
 * box's new state: with shift, every box from the anchor (the last box
 * clicked) to `key` inclusive; otherwise, or with no anchor in `keys`, `key`.
 */
export function tickedRange<K>(keys: K[], anchor: K | null, key: K, shift: boolean): K[] {
  return (shift ? span(keys, anchor, key) : null) ?? [key];
}

/** The items from `from` to `to` inclusive in either order, or null when either is missing. */
function span<K>(keys: K[], from: K | null, to: K): K[] | null {
  const [a, b] = [from === null ? -1 : keys.indexOf(from), keys.indexOf(to)];
  return a >= 0 && b >= 0 ? keys.slice(Math.min(a, b), Math.max(a, b) + 1) : null;
}
