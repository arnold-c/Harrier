// Deleting several things at once from a list's right-click menu: the
// question asked first, and deleting each in turn so one failure does not
// stop the rest.

/** A word in the singular and plural, such as activity and activities. */
export type Noun = { one: string; many: string };

/**
 * The question asked before deleting `names`: one by name, several by
 * count, followed by `note` (in the singular or plural) when given.
 */
export function deleteQuestion(names: string[], noun: Noun, note?: Noun): string {
  const one = names.length === 1;
  const question = one ? `Delete the ${noun.one} “${names[0]}”?` : `Delete ${names.length} ${noun.many}?`;
  const extra = note ? (one ? note.one : note.many) : "";
  return extra ? `${question} ${extra}` : question;
}

/** What deleting several things did: the ids deleted, and the first error, if any. */
export type DeleteOutcome<I> = { deleted: I[]; failed: number; error: string | null };

/** Deletes each id in turn with `remove`, carrying on past failures. */
export async function deleteEach<I>(ids: I[], remove: (id: I) => Promise<unknown>, describe: (e: unknown) => string = String): Promise<DeleteOutcome<I>> {
  const deleted: I[] = [];
  let failed = 0;
  let error: string | null = null;
  for (const id of ids) {
    try {
      await remove(id);
      deleted.push(id);
    } catch (e) {
      failed++;
      error ??= describe(e);
    }
  }
  return { deleted, failed, error };
}

/** The row to select once `removed` rows are gone: the first after them still there, else the last before. */
export function nextAfterRemoving<I>(rows: I[], removed: I[], selected: I | null): I | null {
  if (selected === null || !removed.includes(selected)) return selected;
  const at = rows.indexOf(selected);
  if (at < 0) return null;
  const keep = (r: I) => !removed.includes(r);
  return rows.slice(at + 1).find(keep) ?? rows.slice(0, at).reverse().find(keep) ?? null;
}
