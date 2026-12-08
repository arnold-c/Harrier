// Key chords: a key and its modifiers as text, such as "Cmd+Shift+K".
// Keys are physical (KeyboardEvent.code without its Key or Digit prefix),
// so ⌥ never changes them, and the text is also a Tauri menu accelerator.

type KeyEventLike = Pick<KeyboardEvent, "code" | "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

/** Modifiers in macOS display order: the event flag, the chord name and the symbol. */
const MODIFIERS = [
  ["ctrlKey", "Ctrl", "⌃"],
  ["altKey", "Alt", "⌥"],
  ["shiftKey", "Shift", "⇧"],
  ["metaKey", "Cmd", "⌘"],
] as const;

const MODIFIER_KEYS = /^(Shift|Control|Alt|Meta|OS|CapsLock|Fn|Dead|Unidentified)/;

const SYMBOLS: Record<string, string> = {
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Backquote: "`",
  BracketLeft: "[",
  BracketRight: "]",
  Minus: "-",
  Equal: "=",
  ArrowLeft: "←",
  ArrowRight: "→",
  ArrowUp: "↑",
  ArrowDown: "↓",
  Enter: "↩",
  Escape: "⎋",
  Backspace: "⌫",
  Delete: "⌦",
  Tab: "⇥",
  PageUp: "⇞",
  PageDown: "⇟",
  Home: "↖",
  End: "↘",
};

/** Keys that move the caret or delete text, left to fields even with ⌘. */
const EDITING_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Backspace", "Delete", "Home", "End", "PageUp", "PageDown"]);

/** Chords the macOS menu bar already uses, with what they do. */
export const SYSTEM_CHORDS: Record<string, string> = {
  "Cmd+Q": "Quit",
  "Cmd+H": "Hide",
  "Alt+Cmd+H": "Hide Others",
  "Cmd+M": "Minimize",
  "Cmd+W": "Close Window",
  "Cmd+Z": "Undo",
  "Shift+Cmd+Z": "Redo",
  "Cmd+X": "Cut",
  "Cmd+C": "Copy",
  "Cmd+V": "Paste",
  "Cmd+A": "Select All",
  "Ctrl+Cmd+F": "Enter Full Screen",
};

/** The chord a key press makes, or null for a modifier on its own. */
export function chordOf(e: KeyEventLike): string | null {
  const key = keyName(e.code || e.key);
  if (!key) return null;
  return [...MODIFIERS.filter(([flag]) => e[flag]).map(([, name]) => name), key].join("+");
}

function keyName(code: string): string | null {
  if (!code || MODIFIER_KEYS.test(code)) return null;
  if (code.length === 1) return code.toUpperCase();
  return code.replace(/^(Key|Digit)(?=.)/, "");
}

function split(chord: string): { mods: string[]; key: string } {
  const parts = chord.split("+");
  return { mods: parts.slice(0, -1), key: parts[parts.length - 1] };
}

/** A chord as macOS shows it, such as ⇧⌘K. */
export function formatChord(chord: string): string {
  const { mods, key } = split(chord);
  const symbols = MODIFIERS.filter(([, name]) => mods.includes(name)).map(([, , symbol]) => symbol);
  return symbols.join("") + (SYMBOLS[key] ?? key);
}

/**
 * Whether a chord should act while typing in a field: it needs ⌘ or ⌃,
 * and must not be a caret or delete key.
 */
export function actsInFields(chord: string): boolean {
  const { mods, key } = split(chord);
  return (mods.includes("Cmd") || mods.includes("Ctrl")) && !EDITING_KEYS.has(key);
}

/** Whether keys typed at this element are text. */
export function isTextEntry(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable) return true;
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  return target instanceof HTMLInputElement && !["checkbox", "radio", "button", "submit", "reset", "range", "color", "file"].includes(target.type);
}
