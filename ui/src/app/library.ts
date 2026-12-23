// Library-level actions shared by the menu and the settings view.

import { api, errorMessage, inAppShell, servedByServer } from "../api/client";
import { chooseLocation } from "../lib/dialog";
import { importError } from "./import";

/**
 * Backs the library up: into the backup folder set in Settings → Library,
 * else, in the app with its own library, into a folder chosen now. A
 * server's library is only backed up on the server, into its backup
 * folder: nothing is downloaded. The job's progress and outcome show as
 * toasts (`Jobs.svelte`).
 */
export async function exportLibraryDialog(): Promise<void> {
  try {
    if (await api.backupFolder()) {
      await api.backUpLibrary();
      return;
    }
    if (servedByServer()) {
      throw { message: "set a backup folder on the server first, in Settings → Library: backups stay on the server." };
    }
    const folder = await chooseLocation("folder", "Choose an empty folder for the backup");
    if (folder) await api.exportLibrary(folder);
  } catch (e) {
    importError.set(`Backup failed: ${errorMessage(e)}`);
  }
}

/**
 * In a browser tab on a server's pages, tells the server when the tab
 * closes, so it backs up if its settings say to. The app framing the
 * pages tells the server itself as it quits, so its frame does not.
 */
export function backUpWhenThePageCloses(win: Window = window): void {
  if (!servedByServer(win.document) || inAppShell(win)) return;
  win.addEventListener("pagehide", (e) => {
    // A page kept for Back and Forward is not closed.
    if (e.persisted) return;
    // `keepalive` lets the request outlive the page.
    void fetch("/api/invoke/back_up_on_close", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
      keepalive: true,
    }).catch(() => {});
  });
}
