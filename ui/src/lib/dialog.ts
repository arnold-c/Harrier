// File dialogs. In the app, the Tauri dialog plugin's. On a page served by
// harrier-server, the browser's: files and folders to read are uploaded to
// the server and their paths there returned, files Harrier writes go into
// a folder on the server and are then downloaded, and paths that settings
// keep are chosen by looking through the server's folders.

import { open, save } from "@tauri-apps/plugin-dialog";
import { newDownload, downloadUrl, pickBrowserFiles, saveDownload, upload } from "../api/files";
import { servedByServer } from "../api/server";
import { askConfirm, askPath } from "./ask";
import { baseName } from "./paths";

export const ACTIVITY_EXTENSIONS = ["fit", "FIT", "gpx", "tcx", "gz", "csv", "json"];

/** Where Harrier is to write what the user chose to save. */
export interface SaveTarget {
  /** The path to give the command. */
  path: string;
  /** Where it went, to tell the user. */
  where: string;
  /** Call once the command has written it (downloads it from a server). */
  finish(): Promise<void>;
}

function local(path: string): SaveTarget {
  return { path, where: path, finish: async () => {} };
}

/**
 * The browser's file picker. Browsers open it only during a click or key
 * press, which a menu bar item passed in by the app is not: then a button
 * asks first.
 */
async function browserFiles(prompt: string, options: Parameters<typeof pickBrowserFiles>[0]): Promise<File[]> {
  const activation = (navigator as Navigator & { userActivation?: { isActive: boolean } }).userActivation;
  if (activation && !activation.isActive && !(await askConfirm(prompt, { action: "Choose…" }))) return [];
  return pickBrowserFiles(options);
}

export async function pickActivityFiles(): Promise<string[]> {
  if (servedByServer()) {
    const files = await browserFiles("Choose activity files to import", { multiple: true, accept: ACTIVITY_EXTENSIONS });
    return (await upload(files))?.paths ?? [];
  }
  const picked = await open({
    multiple: true,
    directory: false,
    filters: [{ name: "Activities", extensions: ACTIVITY_EXTENSIONS }],
  });
  return picked === null ? [] : Array.isArray(picked) ? picked : [picked];
}

/** A folder to read from. */
export async function pickFolder(title = "Choose a folder"): Promise<string | null> {
  if (servedByServer()) return (await upload(await browserFiles(title, { directory: true })))?.root ?? null;
  return nativeFolder(title);
}

/** A file to read. */
export async function pickFile(name: string, extensions: string[]): Promise<string | null> {
  if (servedByServer()) return (await upload(await browserFiles(`Choose a file: ${name}`, { accept: extensions })))?.paths[0] ?? null;
  return nativeFile(name, extensions);
}

/** A file to write, named `defaultPath` when it is downloaded from a server. */
export async function saveFile(name: string, extensions: string[], defaultPath?: string): Promise<SaveTarget | null> {
  if (servedByServer()) {
    const file = baseName(defaultPath) || `harrier.${extensions[0] ?? "txt"}`;
    const { batch, folder } = await newDownload();
    return {
      path: `${folder}/${file}`,
      where: "your downloads",
      finish: async () => saveDownload(downloadUrl(batch, file), file),
    };
  }
  const path = await save({ filters: [{ name, extensions }], defaultPath });
  return path ? local(path) : null;
}

/** A folder to write into, downloaded from a server as the zip `zipName`. */
export async function pickExportFolder(title: string, zipName: string): Promise<SaveTarget | null> {
  if (servedByServer()) {
    const { batch, folder } = await newDownload();
    return { path: folder, where: "your downloads", finish: async () => saveDownload(downloadUrl(batch), zipName) };
  }
  const folder = await nativeFolder(title);
  return folder ? local(folder) : null;
}

/** What a path a setting keeps may be, and where to look first. */
export interface LocationOptions {
  /** What the files are called, for the file type menu. */
  name?: string;
  /** The files offered, by extension; all when empty. */
  extensions?: string[];
  /** A new file's name when none is set yet. */
  defaultPath?: string;
  /** The path set now, where the dialog opens. */
  current?: string | null;
  /** The backup folder: on a server, only in its backup roots. */
  backup?: boolean;
}

/**
 * A path a setting keeps, on the computer that has the library: chosen
 * with the Mac's dialogs in the app, and by looking through the server's
 * folders on a page served by a server. `kind` is an existing folder or
 * file, or a file to create.
 */
export async function chooseLocation(
  kind: "folder" | "file" | "new file",
  title: string,
  options: LocationOptions = {},
): Promise<string | null> {
  const { name = "Files", extensions = [], defaultPath, current = null, backup = false } = options;
  if (servedByServer()) return askPath({ kind, title, extensions, current, name: defaultPath, backup });
  const start = current ?? undefined;
  if (kind === "folder") return nativeFolder(title, start);
  if (kind === "file") return nativeFile(name, extensions, start);
  return await save({ filters: [{ name, extensions }], defaultPath: current ?? defaultPath });
}

async function nativeFolder(title: string, defaultPath?: string): Promise<string | null> {
  const picked = await open({ directory: true, multiple: false, title, defaultPath });
  return typeof picked === "string" ? picked : null;
}

async function nativeFile(name: string, extensions: string[], defaultPath?: string): Promise<string | null> {
  const picked = await open({ multiple: false, directory: false, filters: [{ name, extensions }], defaultPath });
  return typeof picked === "string" ? picked : null;
}
