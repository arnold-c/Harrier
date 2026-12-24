// Paths on the computer with the library, as the path browser handles
// them: full paths with `/` between names (macOS and Linux).

/** The last name in `path`: a file's or folder's own name. */
export function baseName(path: string | null | undefined): string {
  return path?.split(/[\\/]/).filter(Boolean).pop()?.trim() ?? "";
}

/** The folder `path` is in, or null for the top (`/`) or a bare name. */
export function parentOf(path: string): string | null {
  const trimmed = path.replace(/\/+$/, "");
  const cut = trimmed.lastIndexOf("/");
  if (cut < 0 || trimmed === "") return null;
  return cut === 0 ? "/" : trimmed.slice(0, cut);
}

/** `name` in `folder`; a full path for `name` stands on its own. */
export function joinPath(folder: string, name: string): string {
  if (name.startsWith("/")) return name;
  return `${folder.replace(/\/+$/, "")}/${name}`;
}
