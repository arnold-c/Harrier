// File dialogs through the Tauri dialog plugin.

import { open, save } from "@tauri-apps/plugin-dialog";

export const ACTIVITY_EXTENSIONS = ["fit", "FIT", "gpx", "tcx", "gz", "csv", "json"];

export async function pickActivityFiles(): Promise<string[]> {
  const picked = await open({
    multiple: true,
    directory: false,
    filters: [{ name: "Activities", extensions: ACTIVITY_EXTENSIONS }],
  });
  return picked === null ? [] : Array.isArray(picked) ? picked : [picked];
}

export async function pickFolder(title = "Choose a folder"): Promise<string | null> {
  const picked = await open({ directory: true, multiple: false, title });
  return typeof picked === "string" ? picked : null;
}

export async function pickFile(name: string, extensions: string[]): Promise<string | null> {
  const picked = await open({ multiple: false, directory: false, filters: [{ name, extensions }] });
  return typeof picked === "string" ? picked : null;
}

export async function saveFile(name: string, extensions: string[], defaultPath?: string): Promise<string | null> {
  return await save({ filters: [{ name, extensions }], defaultPath });
}
