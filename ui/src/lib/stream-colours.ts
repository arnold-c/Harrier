// Colours of data streams (channels such as heart rate, and fields read
// from files), by stream key. Each colour theme has its own; plot tiles can
// colour their streams otherwise in their own settings.

const isHex = (v: unknown): v is string => typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v);

/** Stream colours as stored, keeping only colours. */
export function parseStreamColours(raw: unknown): Record<string, string> {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
  return Object.fromEntries(Object.entries(raw).filter(([k, v]) => k.trim() !== "" && isHex(v)));
}

/** `colours` with `key` set to `colour`, or with null back to its default. */
export function withStreamColour(colours: Record<string, string>, key: string, colour: string | null): Record<string, string> {
  const next = { ...colours };
  if (colour === null) delete next[key];
  else next[key] = colour;
  return next;
}
