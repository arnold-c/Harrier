// Library-level actions shared by the menu and the settings view.

import { api, errorMessage } from "../api/client";
import { pickFolder } from "../lib/dialog";
import { importError } from "./import";

export async function exportLibraryDialog(): Promise<void> {
  const folder = await pickFolder("Choose an empty folder for the backup");
  if (!folder) return;
  try {
    await api.exportLibrary(folder);
    importError.set(null);
  } catch (e) {
    importError.set(`Backup failed: ${errorMessage(e)}`);
  }
}
