// Files moving between this computer and the harrier-server that served
// the page (crates/harrier-server/src/files.rs): files picked here are
// uploaded for commands to read on the server, and what commands write
// there is downloaded.

import { errorOf } from "./server";

type Fetch = (url: string, init?: RequestInit) => Promise<Response>;

/** Asks the browser for files; none when the picker is cancelled. */
export function pickBrowserFiles(
  options: { multiple?: boolean; directory?: boolean; accept?: string[] },
  doc: Document = document,
): Promise<File[]> {
  return new Promise((resolve) => {
    const input = doc.createElement("input");
    input.type = "file";
    input.multiple = options.multiple ?? false;
    input.webkitdirectory = options.directory ?? false;
    if (options.accept?.length) input.accept = [...new Set(options.accept.map((e) => `.${e.toLowerCase()}`))].join(",");
    input.addEventListener("change", () => resolve(Array.from(input.files ?? [])), { once: true });
    input.addEventListener("cancel", () => resolve([]), { once: true });
    input.click();
  });
}

/** A picked file's path within what was picked: a picked folder's name comes first. */
export function relativePath(file: File): string {
  return file.webkitRelativePath || file.name;
}

function encodePath(path: string): string {
  return path.split("/").map(encodeURIComponent).join("/");
}

/** Where uploaded files are on the server. */
export interface Uploaded {
  /** The folder holding them all. */
  folder: string;
  /** Each file's path, in order. */
  paths: string[];
  /** The picked folder itself, when a folder was picked. */
  root: string | null;
}

/**
 * A random batch id. Not `crypto.randomUUID`, which a page framed by the
 * app may not have (it needs a secure context all the way up).
 */
function newBatch(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
}

/** Uploads files to the server; null when there are none. */
export async function upload(files: File[], send: Fetch = fetch): Promise<Uploaded | null> {
  if (files.length === 0) return null;
  const batch = newBatch();
  const paths: string[] = [];
  let folder = "";
  for (const file of files) {
    const res = await send(`/api/uploads/${batch}/${encodePath(relativePath(file))}`, { method: "POST", body: file });
    if (!res.ok) throw await errorOf(res);
    const saved = (await res.json()) as { path: string; folder: string };
    paths.push(saved.path);
    folder = saved.folder;
  }
  // Empty, or missing in some environments, unless a folder was picked.
  const top = (files[0].webkitRelativePath || "").split("/")[0];
  return { folder, paths, root: top ? `${folder}/${top}` : null };
}

/** A new empty folder on the server for a command to write into. */
export async function newDownload(send: Fetch = fetch): Promise<{ batch: string; folder: string }> {
  const res = await send("/api/downloads", { method: "POST" });
  if (!res.ok) throw await errorOf(res);
  return (await res.json()) as { batch: string; folder: string };
}

/** The URL of a file in a download folder, or of the whole folder as a zip. */
export function downloadUrl(batch: string, name?: string): string {
  return name ? `/api/downloads/${batch}/${encodePath(name)}` : `/api/downloads/${batch}`;
}

/** Saves what the server sends at `url` as `name` in the browser's downloads. */
export function saveDownload(url: string, name: string, doc: Document = document): void {
  const a = doc.createElement("a");
  a.href = url;
  a.download = name;
  doc.body.appendChild(a);
  a.click();
  a.remove();
}

/**
 * Hands files dropped on the page to `dropped`, telling `hovering` while
 * files are dragged over it. Returns a function that stops listening.
 */
export function onFileDrop(win: Window, hovering: (on: boolean) => void, dropped: (files: File[]) => void): () => void {
  const over = (e: DragEvent) => {
    if (!e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    hovering(true);
  };
  const leave = (e: DragEvent) => {
    if (e.relatedTarget === null) hovering(false);
  };
  const drop = (e: DragEvent) => {
    const files = Array.from(e.dataTransfer?.files ?? []);
    if (files.length === 0) return;
    e.preventDefault();
    hovering(false);
    dropped(files);
  };
  win.addEventListener("dragover", over);
  win.addEventListener("dragleave", leave);
  win.addEventListener("drop", drop);
  return () => {
    win.removeEventListener("dragover", over);
    win.removeEventListener("dragleave", leave);
    win.removeEventListener("drop", drop);
  };
}
