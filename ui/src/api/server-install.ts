// Imported first by main.ts: before anything calls a command, a page served
// by harrier-server sends its commands to that server (see server.ts).

import { installServerTransport, servedByServer } from "./server";

if (servedByServer()) installServerTransport();
