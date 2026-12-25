# Several athletes, each client with its own open

## Purpose

Records a behavioural decision: a library holds several athletes, and
each client (an app window, a browser tab of a server's library) has one
of them open, sent with every command, rather than the library having
one athlete open for everyone.

## Decision

- **The client sends its athlete with each command**, in a
  `Harrier-Athlete` header, which the app's IPC and harrier-server's
  HTTP both read (`harrier-api`'s `dispatch`). Commands run in a
  `Session`: the host as that client sees it, with that athlete's
  `Library` handle and job queue. A client that sends none gets the
  athlete used most recently. The UI adds the header in one place: a
  Vite plugin points every module's `@tauri-apps/api/core` (the
  generated bindings' included) at `ui/src/api/tauri-core.ts`, whose
  `invoke` adds it. Tauri's own `__TAURI_INTERNALS__.invoke` is
  read-only, so it cannot be wrapped.
- **A `Library` is one athlete's handle** on shared state (folder,
  connection, metrics registry); `for_athlete` makes another. Jobs carry
  their athlete, on one queue.
- **The library opens on the athlete used most recently**: opening one
  (`athletes_open`) records it. A window keeps its athlete across
  reloads in `sessionStorage`; a new window opens the most recent.
- **Switching reloads the window**, so every view starts again with the
  new athlete's data rather than each store having to forget the last.
- **Integrations are each athlete's**: watched folders, food tracker,
  Garmin Connect sync, the bike maintenance link and the calendar feed
  have per-athlete settings (`athlete_setting`), and run for every
  athlete while the host is open, as their options ask. Everything else
  (units, appearance, sports, matching, processing rules, chart scripts,
  backups) is the library's.
- **Start-up work is done for an athlete when a client opens them**,
  once per host: catching up their integrations, re-reading files older
  readers read and stale metrics. A command does it for every athlete.
- **Built-in pages are every athlete's**, kept under one athlete; an
  athlete's copy of one has an id of its own.

## Consequences

- Windows and browsers can show different athletes at once, from one
  app or server.
- Commands and their bindings did not change: the athlete is not an
  argument.
- An athlete's watched folder or Garmin sync brings in data while
  another athlete is open; its metrics catch up when it is opened.
- Each athlete has their own Garmin Connect key, in a file of their own
  outside the library; a key in `GARMIN_PERSONAL_API_KEY` stands in for
  every athlete's.
- A client shows its athlete's jobs and the library's (backups), and
  another athlete's only while it holds up one of its athlete's, as
  jobs run one at a time on one queue: progress says whose a job is and
  whose wait behind it.

## Considered options

- **The athlete as a host-wide setting, switched for everyone**: simpler,
  but a server's clients would switch each other.
- **The athlete as an argument of every command**: explicit, but changes
  every command and binding, for something every command needs the same.
- **Start-up work for every athlete**: keeps everyone current, but makes
  starting slow in proportion to the library rather than the athlete
  shown.
