# An optional Harrier server, with the app as its client

## Purpose

Behavioral and structural decision: let a second computer (a laptop)
read and edit the library kept on an always-on Mac (a Mac mini), over a
private network such as Tailscale, without changing how the desktop app
works for everyone else. Follows the pattern of Macro Tracker's ADR 0011
and ADR 0013 (`arnold-c/macrotracker`).

## Decision

- **The desktop app stays local-first.** By default it bundles the UI and
  the backend and opens a library folder, as before. The server is an
  extra, installed separately.
- **`harrier-server` serves one library.** It opens the library folder,
  runs the job queue, the watched folders, the food tracker, the Garmin
  Connect schedule and the calendar feed, and serves the UI and an HTTP
  API on a loopback address. HTTPS on the private network comes from
  Caddy or `tailscale serve` in front of it. It is installed with
  Homebrew and run by `brew services` (launchd).
- **One command layer.** `harrier-api` holds the commands and the
  `Host` (library, jobs, watchers, schedules) that both the app and the
  server open. Each command is defined once; the app's IPC and the
  server's HTTP dispatch to it by name with the same JSON arguments, so
  the generated TypeScript bindings and behaviour are the same either
  way.
- **The server serves the UI it was built with.** It marks the page
  (`<meta name="harrier-server">`), and the UI then routes Tauri's IPC
  through HTTP: `POST /api/invoke/<command>` for commands and
  `GET /api/events` (server-sent events) for job progress and chart
  script changes. The page and the API share an origin, so there is no
  CORS and no second authentication scheme, and the UI always matches
  the server's API.
- **Access control is the private network.** The server listens on
  loopback only. Requests that change state (every `POST`) must carry an
  `Origin` from the server's `--origin` list, which stops other sites
  open in the same browser from sending commands (CSRF) and DNS
  rebinding.
- **The app can connect to a server.** Settings → Library → Server saves
  the server's origin; the app then shows that origin's pages instead of
  its own library, in a frame filling a page of its own
  (`ui/public/server-frame.html`). Not in the window itself: Tauri puts
  its IPC scripts, read-only, into every main frame, local or remote,
  where they would stand in for the pages' HTTP transport; frames get
  none. The framing page links the two by messages: it passes the menu
  bar's chosen items in, and the pages' menu shortcuts, zoom and
  requests to disconnect or switch server out (a failed switch's reason
  comes back in). If the server cannot be reached at launch, the app
  offers Retry or this Mac's library.
- **One host per library.** The app and the server hold an exclusive
  lock on `harrier.lock` in the library folder while they have it open,
  so a library served by `harrier-server` cannot also be opened by an app
  on the same Mac (two job queues, two Garmin schedules). The CLI does
  not take the lock.
- **Files move with the request.** When the UI comes from a server,
  files it reads (imports, CSVs, plugin and page bundles) are uploaded
  into the library's `uploads/` folder first, and files it writes
  (backups, FIT workouts, page bundles) are written under `downloads/`
  and then downloaded. Settings that name paths (watched folders, the
  backup folder, the chart scripts folder, the food tracker database,
  the calendar feed file) are paths on the server. Backups are never
  downloaded: the server refuses `export_library`, and backs up only
  into the backup folder, on request, on a cron schedule and when a
  client closes. A page chooses these paths by listing the server's
  folders (and, for a file, its files of that type) in a path browser,
  as the app does with the Mac's dialogs. Only the backup folder's
  listing can be limited, by `--backup-root` (`HARRIER_BACKUP_ROOTS`),
  since a backup copies the whole library there. The other settings
  already take any path a page sends (and watching a folder imports
  what is in it), so listing folders and file names for them adds
  little a page could not already reach; `HARRIER_BACKUP_SCHEDULE`, `HARRIER_BACKUP_ON_CLOSE` and
  `HARRIER_BACKUP_KEEP` fix the rest in place of the library's settings.
  They win without overwriting: the library keeps its own choices, which
  the settings show as not used and which apply again once the server
  stops fixing them.
- **Some things stay in the desktop app.** Changing the library folder,
  restoring and resetting the library, and the menu bar. The server
  answers those commands with a message. (Garmin Connect's sign-in
  window was one of them until the sync moved to Garmin's Personal API,
  whose key is entered in the settings like any other.)
- **A small synchronous HTTP server.** `tiny_http` on std threads, like
  the calendar feed server and the rest of the backend, rather than an
  async stack.

## Consequences

- The laptop needs the private network up; there is no offline mode.
- One person at a time is expected. Edits from two places are last write
  wins, and a page shows another computer's changes when it reloads its
  data. Job progress reaches every open page.
- The app on the server's Mac connects to the server too
  (`http://127.0.0.1:<port>`), rather than opening the library itself.
- Native extras are missing from a server page in a browser: the menu
  bar, native file dialogs (browser file pickers and downloads instead)
  and drag-and-drop of folders.
- `ui/src/api/bindings.ts` is generated from the shared command layer,
  so the order of commands in it changes once.

## Considered options

- **Shared library folder (SMB, iCloud, Dropbox)**: no code, but SQLite in
  WAL mode is unsafe on network file systems and sync tools copy the
  database and its write-ahead log out of step.
- **Two-way sync between two full libraries**: works offline, but
  resolving conflicts across every table is far more work than one
  server for one person.
- **Serving from inside the desktop app**: no separate install, but the
  library would only be reachable while someone is logged in with the app
  open, and the GUI process would own the background work.
- **Bundled UI calling a remote API**: needed for offline use, but
  requires CORS and tokens now, for no benefit while connected.
- **axum on tokio**: the usual choice (Macro Tracker uses it), but every
  command here is blocking, the backend has no async runtime, and one
  user needs no more than a thread per request.
