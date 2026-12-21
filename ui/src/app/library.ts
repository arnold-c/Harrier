// Library-level actions shared by the menu and the settings view.

import { api, errorMessage } from "../api/client";
import { pickExportFolder } from "../lib/dialog";
import { importError } from "./import";

export async function exportLibraryDialog(): Promise<void> {
  try {
    const target = await pickExportFolder("Choose an empty folder for the backup", "harrier-backup.zip");
    if (!target) return;
    await api.exportLibrary(target.path);
    await target.finish();
    importError.set(null);
  } catch (e) {
    importError.set(`Backup failed: ${errorMessage(e)}`);
  }
}
