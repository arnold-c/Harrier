// Imported first by main.ts: before anything calls a command, a page served
// by harrier-server sends its commands to that server (see server.ts). A
// page with Tauri's own IPC (the app's main frame) keeps it: Tauri makes
// it read-only.

import { installServerTransport, servedByServer } from "./server";

if (servedByServer() && !("__TAURI_INTERNALS__" in window)) installServerTransport();
