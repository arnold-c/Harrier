# Implementation notes

Decisions made while building from `plan.md`, for review. Items marked
**Review** are the ones most worth a second look; **Needs you** items
cannot be finished from the sandbox.

## Needs you

1. **Build the app on macOS.** The Tauri crate (`app/src-tauri`) needs
   WebKit, so it was written but never compiled here. On a Mac:
   - `yarn install` on the Mac (the Tauri CLI is a dev dependency, so no
     `cargo install tauri-cli` is needed), then `just icons` to generate
     the PNG/ICNS/ICO icons the bundle config lists.
   - `cargo test -p harrier-app` to compile it and regenerate
     `ui/src/api/bindings.ts`, then `yarn test` to type-check the UI
     against them. Done: the committed bindings are now generated.
     `crates/harrier-query/tests/ipc_types.rs` repeats tauri-specta's type
     export so most binding problems also show up in plain `cargo test`.
   - `just dev` to run it.
2. **Releases, signing, notarisation and updates.** Pushing a `v<version>`
   tag (matching `tauri.conf.json`) runs `.github/workflows/release.yml`:
   it builds `Harrier-<version>-universal.dmg`, attaches it to the GitHub
   release (creating it if needed) and renders
   `app/src-tauri/homebrew/harrier.rb.in` into `Casks/harrier.rb` in
   `arnold-c/homebrew-tap`. Needs the `HOMEBREW_TAP_TOKEN` secret, and the
   repository must be public for Homebrew to download the .dmg. Without
   the optional Apple secrets the workflow lists, builds are ad-hoc signed
   and unnotarised; once they are set, drop the cask's caveats and the
   docs' first-launch note. The updater plugin is not wired in yet
   because it needs your public key in `tauri.conf.json`
   (`cargo tauri signer generate`).
3. **Licence text.** Add `LICENSE` (`curl -o LICENSE
   https://www.gnu.org/licenses/gpl-3.0.txt`); the sandbox could not fetch it
   verbatim. Metadata already says GPL-3.0-or-later.
4. **Fixtures.** Drop GPX and TCX files into `activities/` and run
   `cargo test -p harrier-import --config 'env.INSTA_UPDATE="always"'` to
   record their snapshots; review the new `.snap` files.
5. **GoldenCheetah cross-check.** The plan's NP/TSS/hrTSS comparison
   against GC needs GC's exported metrics for the same files. The ski file
   already matches Garmin's own NP (113 W) and TSS (137.6) within the test
   tolerance.
6. **jj housekeeping.** Concurrent jj operations between the sandbox and
   the host left some debris: empty revisions and two stale divergent
   copies of the GPX/TCX revision (the main line keeps `97a27daf`). Run
   `jj abandon rsuswlwy zwzmrywt srustlnu 60a653ba 313de026`.
   Also run `jj file untrack .pi/sessions` so session logs stop landing in
   revisions (`.gitignore` now lists them). The zones and thresholds
   work left more debris: `lllsvlrr` combined two revisions before they
   were rebuilt as `slurlxlz` and `kxymmlql`, and four are empty:
   `jj abandon lllsvlrr zylzrsnq ssytkymw uvzpqzty xyrpktto`. jj here
   sometimes reads a stale operation right after another command (the
   sandbox mount syncs with a delay), so the sandbox now names
   revisions explicitly and waits between jj commands.
9. **Regenerate the bindings for own sports.** `custom_sport` on
   `NewActivity`, `ActivityPatch` and `CalendarActivity` was copied into
   `bindings.ts` from the `ipc_types` export; `just bindings` should leave
   it unchanged. The jj revision `kyozpwlx` is empty debris from a
   `jj new` that raced a describe: `jj abandon kyozpwlx`.
8. **Compile the training-plan commands on macOS.** `commands/training.rs`
   and the calendar feed server in `state.rs` were written without
   compiling the Tauri crate; `bindings.ts` was patched from the
   `ipc_types` export. Run `cargo test -p harrier-app` and check that
   `bindings.ts` comes out the same, then try dragging workouts onto the
   calendar in the webview. Import a plan's openGym… and Liftosaur…
   exports into the apps, which has not been tried.
10. **Try the Garmin Connect Personal API key on macOS.** The sign-in
   window (`commands/garmin.rs`) was removed from the Tauri crate and
   `GarminSettings.svelte` rewritten for a key, without compiling the
   Tauri crate or running `yarn test` (the sandbox's node_modules hold
   macOS binaries); `bindings.ts` was patched by hand to match the
   `ipc_types` export. Run `cargo test -p harrier-app` (bindings should
   come out the same) and `yarn test`. Then create a key on Garmin
   Connect and try it, CLI first: `cargo run -p harrier-cli -- garmin
   set-key`, `garmin sync`; then Settings → Import → Garmin Connect →
   Save key. A made-up key gets HTTP 401 over rustls from the sandbox
   (`cargo test -p harrier-garmin -- --ignored`); untested: that a real
   key's token comes back as plain text (Garmin's Python client reads it
   so), and the platform verifier on macOS. jj: `wqnnsvlx` is an empty
   revision left by a `jj new` that raced a checkout:
   `jj abandon wqnnsvlx`.
7. **Check the Athlete menu and new bindings on macOS.** The Athlete
   menu (`menu.rs`), the `weight_kg` activity edit and the athlete's
   `height_cm` and `zone_priorities` were written without compiling the
   Tauri crate; their entries in `bindings.ts` were copied from the
   `ipc_types` export (`target/tmp/ipc-types.ts`), as were the zone
   rules, AeT thresholds, derived channels, drift and activity-zones
   types since. `cargo test -p harrier-app` should leave `bindings.ts`
   unchanged.
11. **Check the library server on macOS** (`docs/adr/0001-optional-library-server.md`).
   The commands moved to `harrier-api`, the app answers them through one
   generic IPC handler, and the app can connect to `harrier-server`; none
   of the Tauri crate or the UI could be compiled or tested in the
   sandbox (no WebKit; `node_modules` hold macOS binaries).
   - `cargo test -p harrier-app` (compiles it and regenerates
     `bindings.ts`; expect the commands' order to change and
     `libraryLocation` to gain a doc comment, then commit it; CI's
     `git diff --exit-code` needs that), then `yarn test`
     (`tests/server.test.ts` and `tests/files.test.ts` are new).
   - `just dev`: everything should work as before, including streams
     (`get_streams`, `resolve_requests_raw` now go through the generic
     handler as raw bytes), job progress, chart script reloads, the Garmin
     Connect key and the menu.
   - Serve a copy of a library: `yarn build`, then
     `just serve /tmp/lib-copy`, and open http://127.0.0.1:3100 in
     Safari: browse, edit, import files (picker and drag-and-drop),
     export a backup (downloads a zip), and watch job progress. Then
     run the app with `just dev-restartable` and no library (`just dev`
     loses its dev server on a restart, and a library given at launch
     comes before a server), Settings → Library → Server →
     `http://127.0.0.1:3100`:
     it restarts on the server's pages, framed by
     `ui/public/server-frame.html` (Tauri's read-only IPC scripts go
     into main frames only). Check there that the file picker, folder
     picks (`webkitdirectory`), drops and downloads (Export library…)
     work in WKWebView, and keyboard shortcuts once the frame has focus;
     the menu bar is there, its items run and show the page's shortcuts
     (Cmd+, opens Settings), and File → Import Files… asks "Choose…"
     before the picker (no user activation from a menu item);
     Use this Mac's library… goes back; stopping the server and
     relaunching shows the Try Again dialog, whose Quit button closes
     Harrier.
   - jj: `yqllzvsy` and `ztxuqtky` are empty revisions left by `jj new`
     racing a describe: `jj abandon yqllzvsy ztxuqtky`.
12. **Check bikes and the bike maintenance link on macOS**
   (`docs/adr/0002-bike-maintenance-link.md`). The commands and Rust
   were tested in the sandbox, but the UI was not: `svelte-check`,
   vitest and vite need rolldown's native binding, which the sandbox's
   macOS `node_modules` lacks. `tsc` passed on the `.ts` files (with
   `bindings.ts` patched by hand from the `ipc_types` export).
   - `just bindings` (should leave `bindings.ts` as patched, apart from
     the order of the new types), then `yarn test`
     (`tests/bikes.test.ts` is new; the `.svelte` files are unchecked).
   - In the app: Settings → Bikes (add, rename onto another bike's name
     to see it refused, rules, Apply rules), a bike ride's bike picker,
     Edit… on several activities, then Settings → Bikes → Bike
     maintenance against a bike maintenance server (its overview has
     the address and token): bikes appear on both sides, a bike chosen
     in either reaches the other within a minute, and different choices
     land in Bike review in both. On a server page,
     `?activity=<id>` should open that activity.
13. **Check the path browser on macOS.** On a server's pages, settings'
   paths are now chosen in `ui/src/app/PathBrowser.svelte` (shown by
   `Dialogs.svelte` through `askPath`) instead of typed: the new
   `path_choices` command lists any folder, and files of the asked-for
   types; `backup_folder_choices` still keeps to `--backup-root`s.
   In the app, the Mac's dialogs now open at the path set now. The
   Rust was tested in the sandbox; the UI was not (no rolldown native
   binding), and `bindings.ts` was patched by hand (`FolderChoices`
   became `PathChoices` with `files`; `pathChoices` added).
   - `just bindings` (should leave `bindings.ts` as patched, apart from
     ordering), then `yarn test` (`tests/paths.test.ts` is new,
     `tests/files.test.ts` changed).
   - `just serve /tmp/lib-copy`, then in Safari and in the app
     connected to it: Settings → Import → Auto-import → Add folder…,
     Food tracker → Choose… (only `.sqlite`/`.sqlite3`/`.db` files
     listed, double-click chooses), Calendar feed → Choose… (folder,
     then a name), Chart scripts and the backup folder (with and
     without `HARRIER_BACKUP_ROOTS`). The browser should sit above the
     settings dialog, and Escape should close only it.
   - `just dev`: each Choose… opens the Mac's dialog at the current
     folder or file.

14. **Check data processing and editing on macOS** (`plan.md`, Data
   processing and editing). The Rust was tested in the sandbox; the UI
   was not (no rolldown native binding), and `bindings.ts` was patched
   by hand from the `ipc_types` export (`NormaliseOptions`,
   `normaliseOptionsGet`/`Set`; then `ProcessingOptions` and its types,
   `Anomaly`, `StreamProcessing`, `activityAnomalies`,
   `processingOptionsGet`/`Set`, and `processing` on streams requests;
   then `StreamView`, `EditsView`, `EditOp`, `EditCell`, `EditSummary`,
   `EditedRange`, the `activityEdits*` commands, and `edits` on streams
   requests; then `PoolSwim`, `SwimLength`, `PoolSwimView`,
   `LengthFlag(Kind)`, the length ops and `activityPoolSwim`).
   - `just bindings` (should leave `bindings.ts` as patched, apart from
     ordering), then `yarn test`.
   - Settings → Data handling (Reading files, Processing, Merging; the
     latter moved from Library) reads well as one tab.
   - An activity plot's Smoothing setting takes any whole number of
     seconds (0–600), with 0, 3, 5, 10, 30 and 60 suggested.
   - Settings → Data handling → Reading files: the gap reads 25 s, saves, and
     refuses 0. Pool swims read before reader version 3 are re-read at
     start-up; a Forerunner 945 swim should now show its real pace.
   - Settings → Data handling → Processing (`ProcessingSettings.svelte`, never
     compiled): add a rule (Run, treadmill, Speed, mean 30 s), watch the
     preview redraw, Save rules (metrics recompute), and check a
     treadmill run's plots are smoothed and other runs not.
   - Edit data (`views/edit/DataEditor.svelte`, never compiled) in an
     activity's header: the grid scrolls smoothly over a long ride;
     select, type, Delete, drag the fill handle down and up (with and
     without ⌥), copy to and paste from Numbers, Set to…, Revert, Scale
     to distance… and Distance from speed on a treadmill run, Find
     anomalies and click one, ⌘Z/⇧⌘Z inside the grid (and that the
     page's own undo is untouched). The plots above should change with
     each edit (`withDraft` in the page context, `draftVersion`), the
     Draft chip show until Save or Discard, and Close with a draft ask
     first. Then check the summary distance after Scale to distance.
   - On a pool swim, Edit data → Lengths (`LengthsPanel.svelte`, never
     compiled): Split, Merge ↓, Rest/Swum and the pool length change the
     plots' speed and distance at once; Undo puts the lengths back;
     clicking a length selects its seconds; Save updates the distance.
   - jj: `xozunsmn` and `wrqwopyu` are empty revisions left by `jj new`
     racing a describe: `jj abandon xozunsmn wrqwopyu`.

## Layout and naming

- The repo root is the Cargo workspace and a yarn workspace (`ui/`).
  Crates are `harrier-*`: `core`, `import`, `store`, `metrics`, `geo`,
  `query`, `service`, `api` (the commands, by name), `server` (binary
  `harrier-server`), `cli` (binary `harrier`), and `app/src-tauri`
  (`harrier-app`, not a default member).
- **Commands are defined once, in `harrier-api`** (Review): each module's
  `commands!` block gives the functions, a by-name dispatch taking the
  camelCase JSON Tauri sends, and their specta types. The app's IPC and
  `harrier-server`'s `POST /api/invoke/<command>` both call the
  dispatch; `tests/bindings.rs` checks `bindings.ts` calls each command
  with the arguments it reads. A page served by the server swaps
  `window.__TAURI_INTERNALS__` for HTTP (`ui/src/api/server.ts`).
- **Added `harrier-service`** (Review): orchestration the CLI and the app
  share (import pipeline, library, metrics cache, calendar, CP fitting,
  jobs, watcher, pages, plugins, backups), testable without Tauri.
  `harrier-query` depends on it, unlike the plan's diagram.
- Real fixtures live in `activities/` (your files); synthetic ones are
  built inside tests.
- `justfile` replaces the plan's `xtask/` (bindings, icons, dev, bundle,
  seed, perf).
- Bundle id `io.github.arnold-c.harrier` (`identifier` in
  `tauri.conf.json`; keep it reverse-DNS, as signing, notarisation and
  macOS's own folders such as `~/Library/WebKit/<id>` and
  `~/Library/Caches/<id>` go by it). Harrier's own files all live in
  `~/Library/Application Support/Harrier/` (`harrier_service::app_dir`):
  the default library, `location.json` and `garmin_personal_api.json`.
  Earlier builds used the bundle-id folder there; a library or
  `location.json` found in it moves to `Harrier/` on first launch.
  Settings > Library > Reset library deletes the library's own entries
  and restarts empty. The chosen library folder is stored in
  `location.json`, which is no library entry, so it can be moved from
  Settings. For one launch, `--library <path>` or
  `HARRIER_LIBRARY` overrides it (`just dev /tmp/lib`; for the built app,
  `open -a Harrier --args --library /tmp/lib`); the CLI reads the same
  variable.

## Import and normalising

- Format detection by content: FIT magic, XML root (`gpx`,
  `TrainingCenterDatabase`), Liftosaur CSV header, Liftosaur JSON
  (`history` and `settings` keys), openGym CSV header (`exercise_id`,
  `set_type`, ...), openGym backup JSON (`workouts` and `customEx` keys),
  GoldenCheetah `RIDE` JSON;
  gzip is unwrapped first.
- Resampling to 1 Hz interpolates across gaps up to **25 s**
  (GoldenCheetah's limit for Garmin's smart recording; it was 15 s), set
  in Settings → Data handling → Reading files (`normalise` setting,
  `NormaliseOptions`, 1–300 s) for files read from then on; longer gaps
  (pauses, dropouts) become `NaN` and `moving = 0`. Distance is carried
  across gaps. Activities already stored keep their gaps until re-read.
- Spike limits: HR 25–250 bpm, power ≤ 3000 W, cadence ≤ 300, GPS jumps
  faster than 1.5× a per-sport maximum speed are dropped.
- Moving time comes from the speed channel (sport thresholds: bike 1 m/s,
  swim 0.1, others 0.5); without speed, recorded time counts as moving.
- Summary distance and ascent prefer the file's own totals; otherwise
  derived (ascent with 3 m hysteresis).
- FIT: the `sport_profile_name` is a watch profile, not a title, so FIT
  activities get "Morning ride"-style names. `training` maps to Strength
  only with `strength_training`; yoga etc. are Other with the sub-sport
  kept. Running cadence is stored as the file gives it (per leg).
- Sub-sports stay FIT names (`road`, `mountain`, `commuting`, ...) so
  edited, imported and threshold/zone sub-sports match. The activity
  header offers common ones per sport (`SUB_SPORTS` in `lib/format.ts`)
  plus "Other…" for any name; the list filters by them. Changing the
  sport clears a sub-sport the new sport does not list.
- FIT `local_timestamp` is read back exactly despite fitparser converting
  it through the host time zone. GPX/TCX get the offset from the first
  GPS fix's time zone (`tzf-rs`); otherwise the computer's zone.
- Lat/lon are stored as `f32` (~0.5 m precision), like other channels.
- Multi-activity files (TCX, Liftosaur) get per-activity hashes
  `<hash>#<i>`.
- Liftosaur CSV: workouts grouped by start time; duration from the last set
  time + 60 s, or 150 s per set when absent. Unknown exercise names create
  new exercises; seeded aliases cover common lifts.
- Liftosaur JSON ("Export data to JSON file", the app's whole storage):
  only `history` is read; workouts in progress are skipped. Start from
  `date` (the user can edit it), duration from `endTime - startTime`, else
  as for the CSV. Only sets marked done (`isCompleted`, or with completed
  reps in older exports) are kept; a timed set's `completedSetTimer` is its
  duration. Exercise ids are named as the CSV names them (built-in table in
  `liftosaur/exercises.rs`, custom names from `settings.exercises`, plus
  ", Equipment" when not the default), so both exports reach the same
  exercises. Workout and exercise notes become the activity's notes. The
  original is kept as `.json`. Programs are not imported.
- openGym CSV (Settings → Data → "Export as CSV", one row per completed
  set): rows grouped by date, start time and workout name. Times are the
  phone's local clock with no zone, read in this computer's zone; a
  workout without a start time starts at local noon. Duration from
  `end_time`, else 150 s per set. Drops and each side of a unilateral set
  are sets of their own; a weight of 0 (bodyweight) has no load; timed
  sets keep their seconds; RPE and RIR are kept. Exercise names are
  openGym's English catalogue names ("Barbell Bench Press"), so some
  arrive as new exercises until aliased.
- openGym backup ("Export backup (JSON)", the app's profile document as
  is): each workout with a completed set becomes an activity. Start and
  end are exact (ms), with the offset of the workout's own `tz`; without
  `start`, local noon of `d`. The name is the workout's, else its
  routine's. Sets read as for the CSV, from `done` rows (each done side
  of a per-side row; drops as sets); weights in the profile's `unit`.
  The backup names built-in exercises only by id, so names come from
  `harrier-import/src/opengym/catalogue.tsv`, generated from openGym's
  `catalogue/exercises/` by `just opengym-catalogue` (re-run it to pick
  up new exercises; ids are never reused). Custom exercises keep their
  own names, merges (`exMerged`) and drawing aliases (`variantOf`) are
  followed, and an id the table lacks reads "openGym exercise <id>".
  Names as openGym's CSV export writes them, so both imports agree.
  RIR and RPE come from both openGym exports as logged; a set marked
  taken to failure (CSV `set_type` `failure`, backup `"failure": true`)
  with neither is RIR 0, as openGym's own `effort.js rirOf` reads it.
  Liftosaur records RPE only (`Completed RPE` / `completedRpe`); it has
  no per-set RIR, so its sets keep RPE and no RIR.
- **Sets of two recordings of one session** (`service/sets.rs`): when an
  import stacks onto a library activity, or a duplicate scan or merge
  combines two, the sets that are the same (count, reps, loads) gain
  the ratings they lack; otherwise the ones that record more (rated sets,
  then loads, then count) are kept, so a lifting app's log beats a
  watch's counted sets. Reader version 2 re-reads every stored activity
  once at the next start, filling ratings of sets still as imported.
  Licences of the names: `opengym/NOTICE.md` (AGPL-3.0, and MIT for the
  ExerciseDB-derived entries). Body weight, routines and the `.zip`
  backup with media are not read.
- GoldenCheetah: intervals become laps; GC's `PTEST` intervals are not yet
  turned into test intervals.
- **Matching** (Review; `harrier_service::matching`, setting
  `import_match`): every import (by hand, watched folders, GoldenCheetah)
  first matches a new activity to a library one by time. Starts or ends
  within the time tolerance (60 s) are the same session; one starting
  where the other ends (within the tolerance) continues it. A
  GoldenCheetah start a whole number of half hours off (to 14 h), with
  duration within 5 % and the same sport or distance, is the same session
  (GC saving a travel ride's start in the computer's zone). The same
  session is preferred, then the closest times. Sport is not required.
  - Recordings of one session are compared on the streams both have (HR,
    speed, power, cadence, altitude, position): offsets within the time
    tolerance of the clocks are searched (5 s steps, then 1 s) for the
    least mean difference, then each stream's mean absolute difference
    is measured as a percentage of the library stream's 5th–95th
    percentile spread (floors: HR, cadence, altitude 5, speed 0.5 m/s,
    power 20 W, GPS 50 m; position in metres against the track's box
    diagonal). Streams overlapping less than a quarter of the shorter
    recording (or 30 s) are left out. Metadata both hold with different
    values are conflicts (compatible sports are not).
  - Words: the UI calls a same-session merge (Combine) **Stack**, as it
    deepens an activity, and a continuation (Join) **Extend**, as it
    lengthens one (`MODE_LABELS` in `lib/merge.ts`, `mergeKind` in
    `lib/matching.ts`). Code and stored data keep combine/join/matched.
  - **Auto-stack**: with `auto` (default) a match of the same session
    with at least one stream compared, every stream within its tolerance
    (1 %, per-stream overrides), no conflicts and adding no more than the
    time tolerance is merged into the library activity instead of being
    imported: it gains the channels, fields and empty metadata it lacks
    (`activities::fill`, not marked as edits; metrics recomputed; nothing
    replaced) and the file goes in the ignore list as "matched" (shown as
    "stacked onto a library activity") with the measurements, tolerances
    and what it added (`import_ignore.match_json`). Outcome `matched`.
    Settings → Import lists it; "Review" stages it at once without
    stacking (`review_ignored`), "Offer again" lets the auto-import read
    it again (when it will match again). The athlete's three GC files match
    their FIT recordings at 0 % (one ride's speed 0.07 %) and add only the
    weight.
  - Otherwise: a same-session match follows the duplicate policy (by
    hand: the prompt; staged with its match in the review); one that
    continues another is imported by hand, and staged in the review (and
    by a GoldenCheetah import with `ask`). Staged activities carry the
    measured match (`StagedActivity.matched`, cached in `import_match`),
    shown with a Stack or Extend chip; "Compare & merge" opens in that
    mode (`duplicateMergeRequest`; Extend in time order).
  - Review filters (`passes` in `lib/matching.ts`), each narrowing the
    others: Show (all, to compare, no match), Merge (all, stack, extend)
    and Closeness (off, within x %, not within x %; x starts at the
    setting). Closeness uses `within` (same session, streams compared, no
    conflicts, no extra time, every stream ≤ x) and leaves out activities
    with no match either way, so an extension is "not within".
  - Duplicate policy "merge" keeps the stored activity and adds channels
    and fields it lacks, at the offset the streams line up. Laps, test
    intervals and sets of an auto-stacked file are not added.
  - **Duplicate scan** (`harrier_service::duplicates`, job
    `ScanDuplicates`, action `duplicates-scan` in the File menu and
    Settings → Library, after a confirmation): library activities in start
    order are matched by time to later ones (repeatedly, so a session
    recorded three times is caught whole) and compared as imports are.
    The one kept is the one edited, else a device file over a GC export
    or manual entry, else the one stored first. Within the tolerances
    (and with `auto`) the other is stacked onto it (`fold_in`: gaps
    filled, nothing replaced) and deleted; its file goes in the ignore
    list as "matched" and its original stays in the store, so Review can
    bring it back. Other pairs: the other moves to the review list
    (`staged = 1`, its match cached) marked in `library_duplicate`
    (`StagedActivity.from_library`), tagged "Library duplicate" and
    filterable (Show: Library duplicates). Accepting puts it back
    (unmarked); skipping once deletes it as a library activity is (ignore
    list "deleted"); merging drops it as any staged part. Each pair is
    reported as `matched` or `staged`, so the usual summary and review
    prompt follow; no pairs says "No duplicates found".
  - **Decided pairs** (`decided_pair`, lower id first;
    `imports::decide`/`decided`): every pair among activities the user
    decided about together, which the duplicate scan never matches.
    Recorded by `commit_merge` (the merged activity and every part, before
    parts are deleted, so a merge and parts it kept are not offered),
    `accept_staged` (each accepted activity with the library activity it
    matches by time, as the review list offered it) and "Keep separate"
    (every pair of parts). The merged activity also takes on each
    part's pairs with activities outside the merge
    (`DecidedPairs::partners`), so merging C into A, kept separate from
    B, leaves the merge and B alone. A new recording matching either
    activity of a decided pair is still offered: only the pair itself is
    left alone. Undoing a merge keeps the parts' pairs.
- **Recordings** (`harrier_import::recording`, table
  `activity_recording`, `service/recordings.rs`): every activity read
  from a file keeps a SHA-256 of its `RawActivity` as JSON (before
  normalising; `Normalised.recording`, none for merges) with the reader
  version. `stored_file` finds an activity holding a new one by file
  hash, else by recording among library, review and merged-hidden
  activities, so the same session in another file is a `duplicate`:
  openGym's (and Liftosaur's) backups repeat the whole history, and
  their sessions get new `<hash>#<index>` hashes each time. A session
  changed since (a set added, an exercise renamed) has another
  recording and is matched by time as usual. Activities imported before,
  or whose recording an older reader made, get theirs from the original
  (`<hash>#<index>` picks the activity) when a new one starts in the
  same second; each original is parsed once per import
  (`Seen`). Re-reading an activity updates its recording.
  `ignore_file_of` also puts the activity's recording in
  `ignored_recording`, tied to its file's ignore-list entry (removed with
  it when the file is allowed again), so a session skipped for good,
  merged and deleted, or deleted is `ignored` in any later file. Only
  where the ignore list applies (`IgnoreList::Applies`: the auto-import
  and the GoldenCheetah import); imports by hand and "Review again" pass
  `Overlooked`.
- **Auto-import** (Review): Settings → Import watches any number of
  folders (recursively; setting `auto_import`). With review on (the
  default) new files are **staged**: stored as activities with
  `activity.staged = 1`, metrics computed, so the regular pages show
  them, but every listing, the calendar, search, trends, PMC loads,
  curves, CP test efforts, strength progressions and the segment index
  leave them out (filters in `harrier-store`; an activity's own curve
  still loads). A review dialog pops up when an auto-import job stages
  anything, and at start-up if activities wait (a "Review (n)" button
  brings it back). Accept moves them into the library and queues segment
  matching; "Skip once" drops them (offered again when the file is next
  seen); "Skip for good" puts the file's hash in `import_ignore`.
  "View and edit…" shows the chosen ones full screen in the activity
  pane, in place of the tabs. With review off, files are imported at once
  (the old watched folder's behaviour; an old `watch_folder` setting is
  read as that).
- **Leave originals** (Review; setting `leave_originals`, off by default,
  watched folders only): files the auto-import reads are not copied into
  `originals/`; their activities' `source_path` says where they are.
  Re-reading (`Library::original_bytes`) takes the library copy, else
  the file at that path if it still hashes the same, else gives up (the
  activity keeps its data, as when an original is missing). A scan that
  finds a known file at another path, with no library copy and the
  recorded path no longer holding it, records the new path, so files
  moved within the watched folders stay readable. Backups copy in the
  files still in place. "Remove library copies of files in the watched
  folders…" deletes copies whose file is in a watched folder at its
  recorded path and hashes the same (one-off, after a confirmation with
  the count and size). Imports by hand always copy. Turning the setting
  off does not copy back files left in place.
- A watched folder may not be the library folder, inside it or hold it
  (refused when saved, left out when watching): the database changes
  all the time and `originals/` holds every imported file.
- The auto-import skips files already read (by whole-file hash, staged
  or not) and files in the ignore list, which also gets the files of
  deleted library activities and of merged-away activities, so "look for
  files added while Harrier was closed" (a scan of the folders at
  start-up and when the options change, on by default) does not bring
  them back. Importing by hand ignores the list; Settings lists it with
  "Offer again". A file found while scanning is read in full only when
  its hash is new. "Only files modified in the last N days"
  (`scan_days`, default all) limits scans to files whose modification
  time is within N days, checked without reading them, for very large
  folders; files the watcher sees appear are read however old they are.
  A file copied in with an old modification time while Harrier is
  closed is therefore missed by such a scan. File → Scan Watched
  Folders… (action `import-scan`, bindable) scans on demand over a
  timeframe chosen in a dialog (all files by default), whether or not
  start-up scans are on. Scans (manual and at start-up) report as
  "Folder scan" jobs; one that finds nothing new says so in a dialog
  with what it checked. Files the watcher sees appear stay silent when
  already known. A file with nothing readable is reported once and
  listed as "unreadable" (by content, so a half-synced file is read again
  once complete).
- **Fields** (Review): FIT `record` fields with no channel are kept under
  the file's names and units (`stance_time` ms, `vertical_oscillation`
  mm, `enhanced_respiration_rate`, Connect IQ fields such as Stryd's
  `Form Power` or `Leg Spring Stiffness`), as stream rows named
  `field:<key>`. Unnamed `unknown_*` fields are dropped; cumulative ones
  such as `accumulated_power` are kept as they are. A field named like a
  channel gets a ` (file)` suffix. Fields are not range-checked and feed
  no metrics yet. Stryd's `Power` field fills the power channel when the
  file has no native power anywhere (never mixed per record); otherwise
  it is kept as a field beside it.
- `READER_VERSION` (harrier-import) marks what the readers capture. The
  Recompute job (queued at start-up) re-reads activities read by an
  older version from their originals and adds only what the store lacks,
  so edits survive; added channels make metrics stale. Only FIT gained
  fields so far; GoldenCheetah's extra series (`RCON`, `RVERT`, ...) and
  TCX extensions are still dropped.
- **Pool swims** come from their `length` messages: each length at its
  own steady speed (pool length ÷ elapsed time), idle lengths at none.
  A length's time is its `start_time` plus `total_elapsed_time`, never
  its `timestamp`: a Forerunner 945 writes lengths in batches, each
  stamped as its batch is written, which read as lengths minutes long
  (a 1:52/100 m swim came out at 4:02/100 m). Reader version 3 re-reads
  pool swims read before it, replacing their streams and laps.
  `tests/pool_swim.rs` checks a swim against GoldenCheetah's import of
  the same file: speed over moving time within 0.5 %, moving time
  within 1 %. GoldenCheetah lays lengths end to end by their timer time
  and makes a lap at each change between swimming and resting; Harrier
  keeps the clock and the watch's laps.
- **Pool swim lengths** (`harrier_core::swim`, table `pool_swim`):
  `PoolSwim` (pool length and `SwimLength`s: start, duration, swum or
  rest, stroke, strokes, stroke rate, the watch's speed) is what the
  FIT reader builds a swim's speed, distance, cadence and
  `strokes_per_length` from (`reading_at`), and is kept with the
  activity as read (state 0); edited and saved (1) and draft (2) states
  hold edited lengths. `RawActivity.pool` serialises only when present,
  so other activities' recordings are unchanged. Reader version 4 adds
  the lengths of swims read before. `split` halves a length (a missed
  turn), `merge_next` joins two (a turn counted that was not).
- **Miscounted lengths** (Review; `harrier_metrics::lengths`): each swum
  length against the median of up to 6 swum lengths either side (same
  stroke when 3 or more are): 1.7× the time (and 1.5× the strokes, when
  counted) is a missed turn, 0.6× (and 0.65× the strokes) an extra one;
  a slow length with its usual strokes is a pause. Nothing is flagged in
  the Forerunner 945 fixture. Ops `split_length`, `merge_lengths`,
  `length_active` and `pool_length` change the draft lengths in Rust
  (so the UI does not repeat the arithmetic) through the `lengths` op,
  which the UI also sends with the lengths as they were to undo. It saves draft lengths
  and writes speed, distance (carried through pauses and to the end),
  cadence and `strokes_per_length` (where stored) from them over every
  second the old or new lengths cover; saving commits both, so the
  activity's distance follows. `activity_pool_swim` returns the lengths
  with their flags. The data editor shows them in a Lengths tab
  (`LengthsPanel.svelte`) beside Samples, which stays mounted (hidden)
  so its scroll and selection survive switching.

## Garmin Connect

- **Client** (Review; `harrier-garmin`): Garmin's official Personal API
  (`personal.connectapi.garmin.com`; reference: the Swagger docs at
  developer.garmin.com/gc-developer-program/personal/swagger-docs and
  Garmin's Python client, garmin/connect-personal-api-python). The user
  creates a key on Garmin Connect (Settings → Personal API Key; 30, 90,
  180 days or a year; shown once). `POST
  /personalapitoken-service/personal-api/personal-api-key/token` with
  `Authorization: ApiKey <key>` answers a JWT access token as plain text,
  good for 24 hours; there are no refresh tokens. The client renews it an
  hour before its `exp` (as Garmin's client does) and once on a 401; a
  key Garmin will not exchange (400/401/403) is `Error::KeyRefused`. It
  calls the activity list (`activitylist-service`, 50 a page), the
  original-file download (`download-service/files/activity/<id>`, a zip)
  and `userprofile-service/userprofile/settings` for the display name.
  Endpoints sit in `constants.rs`. Requests are a second apart; Garmin
  publishes no rate limits. TLS is rustls with the platform verifier
  (the system's trust store) everywhere: the host needs TLS 1.3, and
  native-tls on macOS (Secure Transport) stops at 1.2, failing with
  "bad protocol version". Only the global host is used;
  China accounts would need `personal.connectapi.garmin.cn` (untested).
- **Key** (Review): entered in Settings → Import → Garmin Connect
  (`garmin_set_key`, a shared command, so a server's settings page can
  set it too) or `harrier garmin set-key` (pasted, or `--from` a file
  such as Garmin's client's `~/.config/garmin/connect-personal-api-key`).
  It is checked by exchanging it before it is kept. It lives in a file
  that is no library's entry (`garmin_personal_api.json`, mode 0600,
  replaced atomically): `~/Library/Application Support/Harrier/` on
  macOS, `$XDG_CONFIG_HOME/harrier/` elsewhere, or
  `$HARRIER_GARMIN_KEY_FILE`. Backups never carry it, resetting a library
  keeps it, and every library syncs with one key. Saving or forgetting a
  key deletes the `garmin_tokens.json` beside it that earlier builds kept
  (the Connect app's OAuth tokens, from the unofficial sign-in this
  replaced).
- **Key from a password manager**: `$GARMIN_PERSONAL_API_KEY` (the
  variable Garmin's own client reads) takes the place of the key file's,
  read by `GarminAccount::open`/`default_account`, so the CLI, the server
  and the app all honour it when started under `pass-cli run --env-file
  .env -- …` (or `op run`). It is never written down; `garmin_set_key`
  refuses while it is set, the settings hide Forget key, and the account
  name recorded with a kept key is not shown. A value with `://` is an
  unresolved reference (`pass://…`, `op://…`) and stops the sync with a
  hint. Tokens are cached for either source in `<key file>.token.json`
  (`garmin_personal_api.token.json`) with the source's SHA-256, and only
  reused for the same source. The app started from the Finder gets no
  variables; the docs run `Harrier.app/Contents/MacOS/harrier-app` under
  `pass-cli run` (untried).
- **Key command**: the key file holds `{"api_key": …}` or
  `{"key_command": …}` (`KeySource`), set in the settings
  (`garmin_set_key_command`) or `harrier garmin set-key-command`, e.g.
  `pass-cli item view pass://…` or `op read op://…`. It runs
  (`key_command.rs`: `/bin/sh -c`, stdin closed, 60 s limit, PATH plus
  `/opt/homebrew/bin` and `/usr/local/bin` for apps opened from the
  Finder; it must print one line) once when set, then only when the
  client needs a token: none cached, within an hour of expiry, or a
  401. The token cache's fingerprint is of the command text, so the
  cached token is checked without running it; replacing the key in the
  manager under the same command keeps the old token until it expires
  or is refused. A failure (`Error::KeyCommand`, with its last stderr
  line) stops the sync. harrier-server refuses `garmin_set_key_command`
  (`desktop_only`, now checked before shared commands), since a page
  could otherwise run programs there; a command set with the CLI on the
  server's computer is used. Untried against a real `pass-cli`: whether
  `item view` of one field prints the bare value (anything over one line
  is refused), and whether its session works from the app.
- **Sync** (`harrier_service::garmin`, `Job::SyncGarmin`): lists Connect
  activities from 14 days before the last sync (the first sync: 30
  days, or from the options' "never before" day), downloads those not in
  `remote_activity`, oldest first, and reads each file with
  `auto_import_bytes`, like a watched folder's file: review or import,
  stacking onto matching recordings, the ignore list. Files are always
  kept in the library (source path `Garmin Connect activity <id>`). With
  review off, likely duplicates are staged rather than only reported,
  as there is no file to import by hand later. An activity is recorded
  as fetched once read (or when Connect has no file for it, a 404);
  other failures are retried at the next sync. No key, a refused key,
  rate limiting or a network failure stops the sync, keeping what was read;
  the last problem shows in Settings → Import → Garmin Connect.
- **Schedule**: with automatic sync on, at start-up and every
  `interval_minutes` (at least 15) while the app runs
  (`schedule::Every`), only with a key. File → Sync Garmin Connect
  and "Sync now" queue a sync whatever the setting. "Fetch everything
  from" forgets fetched ids from a day and syncs from it; files still in
  the library come back as duplicates, skipped ones stay skipped.

## Merging

- **Merge** (Review): `harrier_service::merge`, from an activity's
  Merge… button (picker of activities within a day, week or month) or
  the review (labelled groups, or "Merge with it" on a staged activity
  that looks like a library one). Two modes, shown as "Stack streams"
  and "Extend one after another":
  - **Combine** (Stack): recordings of one session side by side. Each part is
    aligned to the first by correlating up to three shared channels
    (power, HR, cadence, speed, altitude): every lag at 5 s blocks, then
    to the second within ±10 s, at least half the shorter recording
    overlapping (30–600 s of pairs), mean Pearson r ≥ 0.6; a match within
    2 min of the start times' offset wins over one up to 0.05 better
    elsewhere (repeated intervals look alike). Otherwise by start times,
    or at the start when those are over 48 h apart. Each stream comes from
    one part (the first that has it unless chosen); sets from the first
    part with any; summary distance and ascent from the parts that
    give distance and altitude.
  - **Join** (Extend): parts one after another in the chosen order, keeping the
    clock gap when a part starts after the previous ends (else straight
    after it); distance carries on; distance and ascent summed.
  - **Laps** (`merge/laps.rs`, Review): a part's laps are regular when
    all but the last match in distance (±2 %, at least 15 m; snapped to
    common auto-lap distances such as 1 km or 1 mi) or else in time
    (±0.5 %, at least 2 s; snapped to whole minutes), the last is no
    longer, and at least two match. Regular laps are rebuilt over the
    whole merged activity (time laps count only seconds some part
    recorded, so the pause between Join parts is not lapped; distance
    laps follow the merged distance). Defaults: Combine rebuilds by the
    first regular rule in part order, else takes the first part with
    laps; Join rebuilds when every part with laps follows the same rule,
    else keeps each part's laps in turn (one lap per part without). The
    merge view offers every regular rule, and for Combine each part's
    laps: where another recording runs on more than max(2 min, 10 % of
    the chosen part) before or after it, the longest such recording's
    laps are used there, with a lap ending at the junction (trigger
    `merge`); otherwise the chosen part's first or last lap stretches to
    the end. Laps with pauses inside them are not detected as time laps
    (elapsed, not timer, time).
  - Moving is the union of the parts' masks. Name, sport, RPE, notes and
    workout come from the first part (notes joined). Test intervals of
    every part are placed in the merge and measured again from the merged
    streams (power may now come from another recording); intervals within
    5 s at both ends count as one effort marked on two recordings. They
    are rebuilt from the parts with each preview, so intervals added on a
    preview are lost when it is updated: mark them after merging. Segment
    efforts are matched after commit.
- Merges are previewed as staged activities (`staged = 2`) so every page
  and the map can check them; the side panel edits offsets (Combine:
  start relative to the base; Join: gap before each part) with nudges,
  draws the shared stream of the base and the focused part where they
  are placed, and picks each stream's source (or every stream from one
  part at once: "All from …", `streamsFrom`). Rebuilding a preview keeps
  edits made on it. Previews are discarded on cancel and at start-up.
  Switching mode (action `merge-mode-toggle`, Tab by default, not while
  typing in a field) suggests a new plan and previews it at once.
  "Keep separate" (shown when a part is still staged) discards the
  preview and accepts the staged parts as activities of their own
  (`Library::keep_separate`), recording every pair of parts as
  decided so a duplicate scan does not offer them again.
  With merges still queued after this one, "Stop merging" discards the
  preview and leaves the queue (back to the review list if it came from
  there); "Skip this merge" goes on to the next.
- Picking out a part: clicking a part in the side panel (again to undo;
  not on its controls) shows what of the preview comes from it strongly
  and the rest faded (opacity 0.25–0.4), through `MergeHighlights.
  emphasis` (`partEmphasis`, `fieldEmphasis` in `lib/merge.ts`). Stack:
  the streams taken from it (chosen, else the first part that has them)
  are drawn bold in the plots and others faded; the route is bold when
  its latitude is the part's, faded otherwise. Extend: the stretch of the
  preview it fills is drawn bold in the plots (time axis only, as the
  stretch is in seconds) and on the map over a faded route. Title,
  sport and the summary's fields read bold when taken from it (agreeing
  and combined ones too) and fade otherwise; so do its values, its
  streams' rows and its card in the side panel. Distance and other
  totals are not marked.
- Committing drops staged parts (files go in the ignore list as
  "merged"); library parts are kept as copies (default, setting
  `merge_delete_sources`) or deleted, per merge. Kept copies count twice
  in the PMC (and their test intervals in "test efforts" CP fits) until
  deleted; a toast says so.
- Merge labels in the review are a group letter and a position (A1, A2,
  B1; `lib/merge.ts`): for Combine, 1 is the base; for Join, the order.
  "Label as a group" numbers the selection by start time; "Suggest
  groups" labels unlabelled activities of one sport that overlap or start
  within 15 min of the previous one's end. Each group's mode is guessed
  (overlapping times → Combine) and can be switched.

## Metrics

- TSS uses recorded seconds with power (pauses excluded). Bike uses FTP,
  falling back to CP; running uses run CP first. Power metrics apply to
  any sport with power (your skiing has power).
- hrTSS = TRIMP ÷ (an hour at LTHR) × 100, Banister TRIMP with male or
  female constants from the profile; needs LTHR, max and resting HR.
- NGP uses Minetti's cost of running on grade; rTSS uses threshold pace
  stored as speed (m/s), entered as min/km.
- **Skiba's metrics:** `skiba_xpower` (25 s EWMA power, fourth-power
  mean), `skiba_ri` (xPower ÷ CP, FTP standing in) and `bikescore`
  (TSS's formula on xPower and CP). GOVSS turns speed and grade into
  running power (Minetti cost × efficiency + air resistance from a
  frontal area worked out from weight and the athlete's height, 1.75 m
  when unset; no kinetic term), rolls it over 120 s for `govss_lnp`,
  and scores it against the running power at threshold pace on the flat.
  `load_skiba` is GOVSS for foot sports, BikeScore for anything with
  power, else hrTSS.
- **RIR counts as RPE** (`harrier_core::strength`): a set's effort is
  its RPE, else 10 − RIR (clamped 1–10). `session_rpe` is the
  activity's own RPE, else the mean effort of its rated working sets;
  `session_rpe_load` (the lifting PMC, calendar loads) uses it, so an
  unrated session logged with RIR still loads fitness and fatigue.
  `hard_sets` reads the same effort (RPE ≥ 7, i.e. RIR ≤ 3). The
  adaptive planner's load model takes session RPE the same way for its
  internal channel and duration-only fallback, and weights set volume by
  set effort. “How hard it went” (`Library::peak_effort`: the
  activity's RPE, else its hardest set's) decides whether a CP test or
  durability effort is an exact or lower-bound observation for the
  Kalman capacity model and whether a missed planned target is a
  ceiling; e1RM observations already read RIR and now record RIR-only
  sets' effort as RPE for the prediction chart.
- Workout steps can target reps in reserve (`RIR 2`, `RIR 1-2` in the
  text format; “Reps in reserve” in the step editor). Estimates read it
  as RPE 10 − RIR, so planned weight sessions project session-RPE load
  into the lifting PMC like RPE targets; plans leave it unscaled, like
  RPE; FIT exports it as an open target.
- **PMC load models** (`LoadModel`, a PMC tile's "Load models"): the
  built-in lenses sum Coggan's `load` (default), Skiba's `load_skiba`,
  `hrtss` ("TRIMP (hrTSS)": TRIMP normalised so an hour at LTHR is 100,
  ignoring power and pace even where recorded) or raw `trimp`. Lifting
  stays session-RPE × scale. Ticking several models draws one series
  per lens and model, coloured by model.
- `load` = TSS, rTSS or hrTSS, the first there is in the athlete's
  **zone priority** for the sport (Review): `ZonePriority` rows per
  sport and sub-sport on the athlete (JSON column), most specific wins,
  default power › pace › HR, so the default matches the old order. The
  same order picks `tiz_1..7` ("preferred zones"): the first kind with
  data and zones in effect. Strength sessions feed the lifting lens
  through `session_rpe_load` × a scale (default 1) set per PMC tile.
- **Pace zones** divide speed, as % of threshold pace stored as speed,
  counting moving samples only (`tiz_pace_1..7`).
- **Zone rules** (Review): each zone bound is a percentage of a threshold,
  of heart rate reserve or of CP30 (CP + W′/1800, near AnT), or a fixed
  value; `Profile::zone_bounds` works out the values for an activity.
  Templates cover Friel, 80/20, Coggan, Stryd, Karvonen, % max HR and
  Uphill Athlete, numbered from 1 at the bottom with the system's own
  name in brackets; `docs/zones.md` has the translation. Uphill
  Athlete's power and pace zones reuse its HR percentages of AeT.
- **AeT and AnT** (Review): `aet_*` metrics find the longest steady
  40–60 min after the first 10 (98 % moving, 1-min output within ±10 %
  for 90 % of minutes, HR settled ±5 bpm over 5 min) and its HR drift on
  power, else grade-adjusted pace; 3.5–5 % suggests saving AeT HR with
  the first half's power and pace (one source, `aet_test:<id>`, links
  them). `ant_*` take the hardest 30 min (Uphill Athlete's DIY test),
  offered on tests or when its HR beats LTHR; AnT power is saved as FTP.
  Selections show their drift and can save either. `hr_drift` is the
  whole activity's, without the first and last 10 min.
- **Derived channels**: `gap_speed`, `np_power` (30 s rolling) and
  `xpower` (25 s EWMA) are worked out on load, never stored.
- **Anomalies** (Review; `harrier_metrics::anomalies`): detectors only
  flag, as ranges of seconds per channel. Limits per channel and sport
  (HR 30–230 bpm, speed up to the sport's maximum, power 2500 W, ...),
  second-to-second jumps, Hampel spikes (±window median, sensitivity ×
  1.4826 MAD and a floor per channel; runs over 3 s are efforts, not
  spikes; power and cadence only upwards, since they drop to zero when
  coasting), stuck values while moving (HR 3 min, power 5 min),
  dropouts to zero of up to 3 s (power only while cadence is above
  zero), distance going backwards, positions thrown off the track,
  speed against the change in distance (10 s or more), and HR within
  3 bpm of cadence or twice cadence for a minute or more. On the
  fixtures they flag a handful of stretches per activity. `fill`
  interpolates flagged stretches for rules that ask for it.
- **Smoothing** (`harrier_metrics::smoothing`): centred mean, centred
  median, or an EWMA run forwards then backwards (no lag), never across
  a gap; pinned (edited) samples keep their values.
- **Processing rules** (Review; `harrier_metrics::processing`, setting
  `processing`, `harrier_service::processing`): global parameters plus
  rules by sport, sub-sport and stream, resolved field by field from
  the most specific (sport + sub-sport + stream, sport + stream, stream,
  sport + sub-sport, sport, global); longitude follows latitude's rules.
  Defaults flag anomalies and change nothing. They apply on load in
  `Library::streams`/`streams_by_key` (before derived channels), so
  every chart, metric, curve and segment sees them while the store
  keeps what was read; merges and stacking read `stored_streams`, so
  they never store processed values. Non-default rules join the metric
  cache's signature, so any change recomputes every activity (simple
  rather than per activity; revisit if it is slow on a big library).
  Moving, grade and derived channels are never processed.
  `streams` data requests take `processing`: `processed` (default),
  `unprocessed`, or `trial` with options to preview, so any chart can
  show before and after. `activity_anomalies` lists an activity's
  anomalies from its stored streams under the rules set or a trial;
  `processing_options_set` queues a recompute.
- **Edits by hand** (Review; table `stream_edit`, `harrier_store::edits`,
  `harrier_service::edits`): per stream an overlay of a mask and values
  beside the stream as read, saved (`draft = 0`) or a draft (`draft =
  1`, complete in itself: started from the saved edits). Streams load
  as read, then the edits (`EditsView`: saved by default, `draft` for
  the editor's page, `none` for the values as read), then the rules,
  which leave edited samples alone (pinned). `stored_streams` (merges,
  stacking) includes saved edits. Ops: `write` cells (a value, `null`
  for a gap, or `edited: false` back to the file's value; undo sends
  the cells as they were) and `distance_from_speed` (cumulative from
  the distance before, the rest moved by as much). Saving commits the
  draft, marks metrics stale (the command queues a recompute) and, when
  distance was edited, sets the activity's distance to the furthest the
  edited stream reaches; re-reading the file keeps edits and does so
  again. A draft changes no metric. Derived channels cannot be edited.
  `streams` data requests take `edits`; commands `activity_edits`,
  `activity_edits_draft`, `activity_edits_save`, `activity_edits_discard`.
- **Data editor** (Review; `views/edit/DataEditor.svelte`,
  `lib/data-edit.ts`): a dock below the activity's pages (Edit data in
  the header, library activities with streams, not groups), not a page
  of its own, so whichever page is shown follows the draft: while it is
  open `draftActivity` makes the page context's `fetch` ask for that
  activity's streams with `edits: "draft"` (`withDraft`, unless a
  request names its edits), and `draftVersion` reloads the tiles after
  each change (the pane's version is `dataVersion + draftVersion`, so
  lists and the calendar are not reloaded). The grid holds both the
  values as read and the draft (two streams requests, unprocessed),
  draws only the rows in view (22 px rows), shows values in the user's
  units (speed as pace where the sport reads so, typed as m:ss), and
  sends each change as `write` ops with the cells as they were for
  undo; ops worked out by the backend (distance from speed) reload the
  grid. The fill handle continues a least-squares line through the
  seed (a step for two values), copies one value, or repeats with ⌥.
  Grid selections set the shared selection on a time axis. Find
  anomalies asks for the draft's under the rules set and colours cells.
- **Processing settings** (`ProcessingSettings.svelte`,
  `lib/processing.ts`): global row and rules table, saved explicitly
  (each save recomputes every activity); the preview draws the chosen
  stream of a recent or the selected activity as stored and under the
  rules being edited (`trial`), with their flags shaded. Docs:
  `site/src/content/docs/library/cleaning-and-editing-data.mdx`.
- **Pace in activity plots**: the panels' `pace` and `gap_pace` keys are
  fetched as `speed` and `gap_speed` and turned into pace in the UI
  (`lib/pace.ts`), after smoothing, on a reversed axis with pace zones.
  The tile's `pace_unit` picks per km, mi, 500 m, 100 m or 100 yd; `auto`
  follows the sport (rowing /500 m, swimming /100 m or yd, else km or
  mi by the sport's units). Other stream pickers do not offer pace.
- **Suggested workout zone**: the highest zone with ≥ 20 % of the time in
  zones at or above it; workout zones now run to 7.
- **Activity weight** (Review): `activity.weight_kg` overrides the
  weight entries for that activity (`Profile::activity_weight`), for
  metrics, range stats, W/kg streams and per-kg curves. A merge keeps the
  first part's.
- **Food tracker** (Review): Settings → Import watches a food tracker's
  SQLite database (`FileWatcher`: the file, `-wal` and `-journal`, not
  `-shm`, which reads change; a size/mtime fingerprint skips no-op
  events, such as our own read-only open creating an empty `-wal`). A
  sync job reads `weigh_ins` (soft-deleted rows left out) into `weight`
  entries with source `food tracker`, one per day, the (running) mean of
  that day's weigh-ins; days with a weight from another source keep it,
  and entries whose weigh-in went are removed. Several tracker users need
  a choice. The tracker stores no trend, so with "trend weight" on
  Harrier works it out as `trend_weight` entries the way the tracker
  does (`causal_trend_weights`): an EWMA (α default 0.1, settable to
  match) updated only on weigh-in days and carried across gaps, one
  entry per day through the last weigh-in. With "use for
  activities", `Profile::weight` prefers the latest trend weight unless a
  scale weight is newer. The weight chart's own Line setting (rolling
  average or trend weight) picks the line drawn through the scale-weight
  dots; it is per tile, not global. Settings the line makes moot (the
  average's days) are hidden through `JSONSchema.visible`, a predicate
  for built-in charts only.
- **PMC is computed on demand** from cached per-activity loads, not stored
  as a daily series (Review): five years take ~1 ms, so caching was not
  worth the invalidation logic.
- Metric caches are invalidated by a registry signature (keys and
  versions) and by profile edits from their date onward; recompute runs as
  a background job.
- Mean-max curves are stored on a fixed ~400-point duration grid (1 s to
  12 h) so range curves combine by maximum. Power gaps count as zero;
  other channels skip windows with gaps.
- CP candidates from "all activities" use the range curve at 1–60 min
  durations within the window; the 3-parameter model is fitted by
  Levenberg–Marquardt from the 2-parameter fit.
- Zone templates are code for now (bike 5-zone Coggan, run 5-zone Stryd,
  run pace 5-zone, HR 5-zone %LTHR); users edit proposals before saving. Check the Stryd
  percentages before release, as the plan says.
- Custom Rhai metrics run after all built-ins and can read them with
  `metric()`. `channel()` returns recorded samples (gaps left out) so the
  plan's example works on activities with pauses; `channel_raw()` keeps
  one value per second with `()` for gaps. No clock, file or network;
  20 M operation limit.

## Data path and UI

- **Settings dialog** (Review): Settings is a large dialog over the
  dimmed, inert app (no longer a tab), with a tab per area. **Data
  handling** holds how recordings become an activity's data wherever
  they came from: Reading files (gaps), Processing and Merging (which
  was under Library); Import keeps getting files in. Its search
  (`lib/settings-search.ts`) filters the rendered DOM: each section is
  a `[data-section]`, its items the rows of `.form`/`.fields` and
  table bodies, so new settings are searchable without an index. Words
  found are marked with the CSS Custom Highlight API where available.
- **Athlete** (Review): rarely changed details (name, sex, birth year,
  height, default weight) and zone priorities are in the Athlete settings
  dialog; the Athlete tab keeps the dated values. Units are only an app
  setting; `athlete.units_pref` is left in the schema, unread. The
  Athlete menu reaches the dialog, the body-metric import, thresholds and
  each sport's zones. Multiple athlete profiles are not built yet: the
  schema has `athlete_id` everywhere, but the app still uses athlete 1.

- Charts get data only through data requests. The batch is resolved by
  `resolve_requests_raw`, which returns a binary envelope (JSON header +
  raw `f32` arrays) instead of JSON. Streams are downsampled with a
  gap-aware LTTB that always keeps first, last, min and max points.
- A `streams` request's `channels` takes channel names and field keys
  alike (`StreamKey`, serialised as the bare name); field series carry
  their unit. `stream-info` lists an activity's channels and fields. The
  plot settings' panel editor (`StreamPanels.svelte`) offers them, with
  "Show all" adding a panel per stream not shown.
- **Chart scripts** (Review): `.js` files in a folder the user chooses
  (setting `charts_folder`, default `<library>/charts`), each a chart
  type `script:<file name>`. A script's default export is
  `{ name, scope, settings, schema, data(ctx, s, h), draw(el, data, ctx, s, h) }`
  (`chart_scripts/harrier.d.ts`); `ui/src/scripts/runtime.js` adapts it
  to a chart type inside the frame, builds the settings form from
  `settings`, and provides the helpers `h`. The folder is watched
  (`ScriptWatcher`, 80 ms settle); a save sends the source to the
  script's tiles, which re-import it and redraw in place, reusing their
  data when `data()` asks for the same requests, and carry over settings
  still at their old defaults. A failing draw keeps the last good
  drawing, shows `file:line:col` (clickable: opens the editor there) and
  writes `.harrier-errors` for `:cfile`. Scripts are sandboxed like
  plugins but may make any read-only request. New scripts open with the
  `chart_editor_command` setting (run by the login shell with `{file}`
  and `{line}`; empty runs `$VISUAL`/`$EDITOR` in a Terminal window via
  `osascript`) unless `chart_open_on_create` is false, when a toast gives
  the path. `harrier-data.d.ts` is generated from the request types by
  `crates/harrier-query/tests/ipc_types.rs`. Backups include the scripts
  (restored into `<library>/charts`, and the restore clears
  `charts_folder` so the restored library uses them). Not yet: page bundles do not carry
  scripts, and there is no in-app editor.
- **Chart script imports** (Review): frames load code from blob URLs, which
  cannot resolve relative imports, so `ui/src/scripts/modules.ts` resolves
  a chart's imports itself with `es-module-lexer` (its asm.js build; the
  app CSP has no `wasm-unsafe-eval`): `./` paths within the folder,
  package names through `imports.json` (flat or import-map style, with
  `"name/"` prefixes), and `"d3"`, a module over the frame's global.
  Specifiers become tokens the frame swaps for blob URLs, dependencies
  first, so import cycles and computed `import()` paths are refused. URLs
  are refused (no network). Charts are top-level `.js` files only;
  subfolders hold shared modules, and the watcher is recursive (not
  `node_modules`), so a save refreshes every chart depending on the file.
  Arquero is not bundled: users vendor a self-contained ES module (recipe
  in `harrier.d.ts`).
- Chart scripts can declare `streams`, named groups of any number of
  stream names (`{ x: ["speed"], y: ["hr"], z: [] }`), each a stream
  picker in the tile's settings; without `data()`, every stream of every
  group is read at full resolution. `h.columns` aligns a streams result
  into equal-length `Float32Array`s by sample (union of x, `NaN` for
  missing), usable by Arquero as is. Helpers throw on anything that is not
  a stream name. Errors are located in whichever module failed; the
  quickfix file tags each line with the chart that ran it.
- Colour settings: a script setting with `format: "colour"` in its
  `schema` is chosen as automatic, one colour (a colour picker), or by a
  stream (with optional low and high colours; viridis otherwise). Values
  are `{}`, `{ colour }` or `{ stream, low?, high? }`; a string default
  is a colour. A stream chosen this way is read with the groups, and
  `h.paint(setting, columns)` turns the setting into colours.
- Renaming a chart (tile bar "Aa") writes `<slug>.js` with its `name:`
  line set; the `chart_rename` setting picks copy (default: the tile uses
  the copy) or move (old file deleted, every user page's tiles updated;
  no alias is kept).
- `ChartContext` adds `fetch` (extra read-only requests, used for zoomed
  windows) and, for built-in charts only, `actions` (notes, RPE, test
  intervals). Plugins never get actions.
- The selection strip calls `range_stats` (a command, not a request) and
  offers "Add as test interval" and "Create segment".
- Hover and selection are shared in x-axis units; distance selections are
  mapped back to seconds through the distance stream.
- Pages share as `.harrierpage` **JSON bundles**, not zips (Review): a
  page, the custom metrics it uses and the plugin ids it needs.
- Backups are a **folder** (database via `VACUUM INTO`, originals,
  plugins, chart scripts), not a zip; restore replaces the library and
  restarts. Preferences live in the database's settings so backups carry
  them; localStorage only caches them for start-up (custom overview
  ranges, `overview_custom_ranges`, moved there from localStorage).
- **Plugins** (Review): sandboxed `srcdoc` iframes (`allow-scripts` only,
  CSP `default-src 'none'`), d3 injected as text, a checked postMessage
  protocol limited to the manifest's request kinds. Because a `srcdoc`
  frame inherits the app's CSP, the app CSP allows `'unsafe-inline'` and
  `blob:` scripts and Tauri's CSP script hashing is disabled
  (`dangerousDisableAssetCspModification: ["script-src"]`). A custom URI
  scheme serving the frame would let the app CSP stay strict; worth doing
  before opening plugins to others.
- Maps: a configured MapLibre style URL and key, or a plain background.
  Light and dark mode each have a style (`map_style_url`,
  `map_style_url_dark`, which falls back to light mode's); maps use the
  one for `ctx.theme`, switching as tiles remount on a theme change.
- **No `prompt`/`confirm`/`alert`.** The macOS web view returns null from
  `window.prompt` and does not show `confirm` reliably, so the UI asks
  through `lib/ask.ts` (`askText`, `askConfirm`, shown by
  `Dialogs.svelte`) and posts toasts with `notify`.
- The route map tile (`map/RouteMapView.svelte`) has a panel of laps,
  test intervals and the activity's segment efforts (`activity-efforts`
  request). Choosing items highlights them, fits the map and sets the
  shared plot zoom (`zoomRange`, `ChartContext.zoom`, built-in charts
  only). A chosen segment lists its efforts, filtered by dates and
  fastest N, for a replay (Review): all efforts start together and each
  is placed on this activity's track through the segment by the fraction
  of its own distance covered, so each reaches the end exactly at its
  elapsed time.
- The Segments tab is a page tab like Activities and Overview (tab
  `segments`, built-in page `segment-efforts.json`), so its tiles resize,
  fit the window and can be rearranged. Charts with scope `segment`
  (map, progression, efforts table, overlay) get `ctx.segment` and the
  `segment` and `segment-efforts` requests, and share the table's date and
  fastest-N filter and ticks through `ctx.effortChoice` (built-in only;
  plugins cannot target segment pages yet). The overlay shows any number
  of ticked efforts for one channel by distance or time, or the time gap
  to an anchor effort (the fastest ticked unless one is chosen in the
  table) at even fractions of the segment, plotted against the anchor's
  distance. The table filters by season or dates, average HR and power
  ranges and fastest N, and sorts by any column. The Laps page lists
  segment efforts under the laps with the same summary columns.
- **Charts keeping their own settings** (Review): `ctx.saveConfig`
  (built-in charts on pages) stores new settings for the chart's tile
  where its settings form would (the sport's settings when the tile has
  them, else the page), saving the page at once unless it is being
  edited. The efforts table uses it for its columns (setting `columns`,
  also toggled from its right-click menu). Hovering the overlay marks
  every ticked effort's point there (`linesAt`) and writes the values of
  a few beside their points, on slightly see-through boxes, rather than
  in a tooltip, which covered them
  (`spreadLabels`: the two ends, the anchor, some spread between, none
  closer than a line of text, at most six; plus the effort pointed at,
  with its date). Resting on a replay marker labels each effort where
  the replay has it instead
  (`linesAtTime`), pinned and following the clock (so it can be
  scrubbed from the replay controls) until the pointer moves over the
  plot away from the markers. The overlay's selects are kept as its settings too, and the
  time gap can be drawn by the anchor's time as well as its distance.
- Replays run on a clock per page context (`lib/clock.ts`,
  `ctx.replay`): the activity map's panel, and on the Segments tab the
  map (riders) and the overlay (a marker on each effort's line) share it,
  with play, pause, speed and seek.
- Hovering the activity map marks every pass of the hovered spot on the
  plots (`hoverMarks`), so laps and out-and-backs show as separate points.
- Tile settings can be kept per sport or sport and sub-sport
  (`layout/tile-defaults.ts`, setting `tile_defaults`), chosen with
  "Settings for" in a tile's settings while editing an activity page.
- Tauri event names come from tauri-specta (`jobs-progress`,
  `menu-action`) rather than the plan's `jobs://progress`.
- **Places** (Review): offline reverse geocoding (`harrier_geo::place`)
  with the GeoNames places of 1000+ people that `reverse_geocoder`
  bundles (~7 MB in the binary; its index builds in well under a second
  on first use). Each activity stores the distinct nearest places at its
  start, end and every minute (`places_json`; NULL until looked up, so
  the Recompute job queued at start-up fills in older activities). The
  list's search matches them. Limits: this is the nearest populated
  place, not the municipality containing the point, so boroughs
  GeoNames lists separately (North York, Scarborough) keep their own
  names, rural routes take the nearest town's name, and countries are
  ISO codes ("CA"), so "canada" finds nothing. City boundaries would
  need an online geocoder such as Nominatim, which sends locations off
  the computer. GeoNames data is CC BY 4.0, credited in the README;
  credit it in an About box too before release.
- Workout zone (1–5) and a one-line workout code are set on the Summary
  tile. Zone labels are generic (`WORKOUT_ZONES`: Z1 Recovery … Z5
  VO2max), not the athlete's zone-set names. Codes are suggested
  fuzzily as you type (`lib/fuzzy.ts`, `lib/autocomplete.ts`); filtering
  is SQL `LIKE`, so every word of the code filter (or the search) must
  appear. The RPE filter matches the rounded RPE. GoldenCheetah's
  "Workout Code" tag is imported.
- Sidebars (Activities, Overview, Segments; `layout/SplitView.svelte`)
  resize and collapse; their state is kept in `localStorage`, so per
  computer rather than in the library.
- Page grids use gridstack's `float` mode: tiles stay where they are put
  instead of floating up, so a tile resized from its top or left edge
  keeps its bottom or right edge (handles on every edge and corner).
  Gaps left by moving a tile are no longer closed automatically.
  Double-clicking a tile's bar fills the largest free rectangle around
  it (`fillSpace`), and again restores it.
- Page grids scroll vertically. Activity and segment pages still fit
  their rows to the space, but rows never shrink below 12 px (36 px while
  editing, so every tile's bar can be grabbed); a page with more rows
  than that fits scrolls instead of hiding the tiles below.
- **Page undo** (Review): every change to the shown page (moves,
  resizes, fills, added and removed tiles, settings, renames, columns a
  chart keeps) is recorded with `lib/undo.ts`, also across saving it, and
  starts afresh when another page is shown or changes are discarded.
  ⌘Z and ⇧⌘Z undo and redo it outside text fields (whose typing they
  undo instead), entering edit mode, so an undone change after a save is
  saved again with Save. The actions `page-undo` and `page-redo` have no
  default chords, since the menu's Undo and Redo own those; PageView
  handles them directly, unless the user binds them to an action.
  Undo re-creates the grid so gridstack reads the tiles' places again.
- **Keyboard shortcuts** (Review): every command is an action in
  `app/actions.ts`; the component that can run it registers a handler
  while mounted (`onActions`), so page actions act on the shown tab's
  pages. Settings → Shortcuts binds any number of chords per
  action; changes from the defaults are saved as `keybindings`. Chords
  are physical keys (`KeyboardEvent.code`, e.g. `Shift+Cmd+O`), which
  is also the Tauri accelerator syntax: menu items (ids = action ids)
  start without accelerators and the UI sets each to its action's
  first chord (`set_menu_shortcuts`); the key handler leaves that chord
  to the menu. Each action has a scope (`scopeOf`): anywhere, or the
  screens whose components register its handler (by group, e.g.
  Overview → overview tab; menu items are anywhere). Chords only
  conflict between actions whose scopes overlap, so e.g. ⌃J can step
  activities on the Activities tab and seasons on Overview; a key
  press runs whichever bound action has a handler. Only the tabs,
  Settings (⌘,), search, import, zoom, text size, the merge mode
  switch (Tab), calendar stepping (← →) and clearing the plot
  selection (Escape) have defaults. Escape closes the topmost popup
  before anything else, and a handler returning `false` (nothing to
  clear) leaves the key to other uses. Chords without ⌘ or ⌃ do nothing
  in text fields. The import, scan, search and export items go at the
  top of the default menu bar's File menu (above Close Window) rather
  than in a second File menu. `src/menu.rs` was written without compiling here
  (needs WebKit); `bindings.ts` was edited by hand to match, so
  regenerate it on the Mac.
- **Search palette runs actions too** (Review): ⌘K lists up to five
  actions above the activity and day-note hits; these are the actions
  something on screen has a handler for (`canRun`), which includes
  every menu bar item, since menu item ids are action ids. Each query
  word must appear in the action's label or group (`matchActions`).
  A leading `>` searches only actions, with fuzzy letter skipping, and
  lists all of them for a blank query. It is one palette rather than a
  separate ⇧⌘P, so there is only one shortcut to learn.
- The auto-import, review and merge commands (`commands/review.rs`,
  `commands/merge.rs`, `auto_import_get/set` replacing
  `set_watch_folder`) were written without compiling the Tauri crate;
  `bindings.ts` was edited by hand from the types
  `crates/harrier-query/tests/ipc_types.rs` exports, so regenerate it on
  the Mac.
- **Adaptive training planner** (Release 5, Phases 1–6): implemented in
  `crates/harrier-model` (pure Rust, `good_lp` + `microlp` MILP solver with
  beam-search fallback, 6-channel 3D load model, Kalman filter + RTS smoother,
  coupled CP/W′/Pmax EKF, shared-muscle strength pair, truncated-normal
  censored updates, Student-t robust errors, BOCPD epoch detection, power-meter
  offsets, AIS HRV/RHR readiness baselines & overrides, pure-Rust GBDT +
  stacked ensemble, walk-forward backtester), schema migration `018_adaptive_planner.sql`,
  `harrier-store::planner`, `harrier-service::planner`, `harrier-query`
  (`capacity-forecast` and `plan` requests), `app/src-tauri/src/commands/planner.rs`,
  and Svelte/d3 UI (`TodayPanel`, `PlanView`, `PlannerSettings`,
  `charts/planner.ts`). Like `review.rs`/`merge.rs`, `commands/planner.rs` was
  written without compiling the Tauri crate on Linux; `bindings.ts` was updated
  to match `ipc_types.rs`, so regenerate `bindings.ts` with `just bindings` on macOS.
- **Sports** (Review; Settings → Sports, setting `sports`,
  `lib/sports.ts` and `lib/sports.svelte.ts`): every sport's name,
  colour and offered sub-sports can be changed and reset. Built-in
  sports cannot be deleted (activities, thresholds, zones and workouts
  name them), only hidden from the sport pickers (the list filter still
  offers them). The user's own sports each count as a built-in sport
  (`base`) for metrics, thresholds, zones, units and tile settings; an
  activity stores the built-in sport and the own sport's key
  (`activity.custom_sport`, migration 037). Deleting an own sport makes
  its library activities the built-in sport again (staged ones keep
  the key, read as the built-in sport). `SPORT_LABELS`, `SPORT_COLOURS`
  and `SUB_SPORTS` are reactive state with the user's changes; tiles
  redraw through `paletteVersion`. Workouts, plans, segments, zone
  priorities and the calendar's sport totals still use built-in sports
  only. The list's sport filter reads own sports in the browser (the
  backend filters by built-in sport).
- **Stream colours** (a colour theme's `streams`, edited in their own
  section of the theme editor, Settings → Appearance): colours of
  channels, and of file fields added by name, for every plot, curve and
  chart script, by stream key; streams a theme leaves out keep their
  usual colours, as both built-in themes do. The current theme's are
  applied by `followThemeStreams` in `lib/theme-streams.ts` (tiles redraw through `paletteVersion`
  only when they change). An activity plot tile's `colours` setting
  (format `stream-colours`) colours its own streams over those.
- **Editing several activities** (list right-click → Edit details, action
  `activity-edit-picked`; `lib/bulk-edit.ts`): only the ticked fields
  change (sport and sub-sport, workout code and zone, RPE, weight,
  keywords added, removed or replaced), each activity patched where it
  differs, one `update_activity` call each. A group's own row is not
  edited.
- **Numbers under the lap lists** (`charts/range-stats.ts`, host action
  `rangeStats`): the plots' laps table and the map's panel show the
  numbers of the lap or segment hovered, else the laps chosen, else the
  selection, else the whole activity, below their scrolling lists. The
  plots keep the table (when its setting is on) without laps to list.
  The selection strip keeps its actions, time and distance.
- **Chosen laps** (`chosenRanges` in `state/context.ts`, `ctx.chosen` and
  `ctx.choose`, `charts/choice.ts`): laps, parts, test intervals and
  segment efforts chosen in any list (the plots' laps table, the map's
  panel, the Laps page's table) are one choice for every page of the
  activity, keyed alike in each list (`lap:<idx>`, `part:<idx>`,
  `test:<id>`, `seg:<effort id>`). Every list marks them and offers
  Clear; their span is the selection, the plots zoom to it and the map
  frames them (else the selection, else the whole route). A plain click
  on the only one chosen unchooses it; shift and cmd/ctrl make runs and
  add. A brushed range (`ctx.setSelection`) unchooses them, and is also
  zoomed to; a click on the plots, Escape or Clear clear the selection
  and zoom back out. Switching the x axis clears both, as they are in
  its units. The choice is no longer the map's own, so leaving a page
  keeps it.

## Training plans

- **Workouts** live in `crates/harrier-workout` (model, text format,
  target resolution, estimates, built-ins). The text format is parsed
  and printed only in Rust; the UI reaches it through the
  `workout_text_parse` and `workout_text_print` commands, so there is one
  grammar. The printer tries spellings in order and keeps the first that
  reads back exactly (falling back to `12.5s`, `1234.5mtr` or `3.7m/s`),
  so any value the step editor sets survives the text.
- **Library**: built-ins are code (`library.rs`, ids `builtin:<slug>`);
  custom workouts are rows of `workout` (`026_workouts.sql`) with string
  ids of their row id. Saving bumps `version`. Deleting archives, so
  planned workouts that link to a workout keep it.
- The workout library is a sidebar on the Calendar tab (“Workouts”
  button, remembered as the `calendar_library` setting). The editor
  (`views/workouts/WorkoutEditor.svelte`) shows the step editor and the
  text side by side with a profile chart and the estimate on today's
  thresholds; the caller passes its save actions.
- **Planned workouts** (`027_planned_workouts.sql`, `PlannedWorkout`):
  `own_json` NULL means the row follows `workout_id`, scaled by
  `volume_scale` (work steps' lengths, rounded to 5 s / 10 m / a rep)
  and `intensity_scale` (W, bpm, speed and percentage targets; zones
  and RPE unchanged). The editor's “Save this day” gives the row its
  own copy (only when the steps changed); “Save to workout” saves the
  library workout and makes the row follow it unscaled; “Save as new
  workout” adds one derived from the old link. Saving a custom workout
  from anywhere first freezes linked rows that are done or dated before
  today (they get their old content as their own copy), so history does
  not change. “Revert to library” drops a row's copy.
- The calendar shows planned workouts as dashed chips (✎ when edited
  for the day) and a week's planned totals (Coggan load); the day panel
  adds library workouts or a one-off written workout.
- **Drag and drop** (`lib/drag.ts`) uses pointer events, not HTML5
  drag and drop, so Tauri's window file drop (`dragDropEnabled`, used
  for importing) cannot swallow it; the ghost follows the pointer and
  `elementFromPoint` finds the zone. Library workouts drop onto a day
  (month view) or an hour from 05 to 22 (week view, which also has an
  untimed area); planned workouts move between days (keeping their time
  in the month view) and Alt/Option on release copies. A drag swallows
  the click that follows it. Escape cancels. Not tried in the macOS
  webview yet.
- **Matching** (`service/compliance.rs`): every `compute_metrics` ends
  by matching the activity to a planned workout of its sport on its
  local date that nothing has done (nearest planned time; untimed counts
  as noon). Placing a workout on a day already begun matches that day.
  “Done by” in the planned editor relinks by hand (moving the link off
  any other planned workout). Compliance compares duration and Coggan
  load (session RPE for strength): score = 1 − mean |1 − actual ÷
  planned|, each capped at 1.
- **Feedback to the capacity model** (Review): for each work step of
  ≥ 3 min with a target that resolves to power, the activity's best
  average power over the step's length either meets 98 % of the target's
  low end — a lower bound on CP of best − W′/t — or, when the activity's
  RPE is ≥ 8, misses it — an upper bound of target − W′/t. Each planned
  workout keeps one floor (the highest) and one ceiling (the lowest) as
  `observation` rows with `source = 'planned:<id>'`
  (`028_planned_matching.sql`), replaced on every rematch, and
  `build_capacity_history` reads them like other stored observations,
  so the next refit and forecast take them in. The rolling “Kalman CP”
  chart already uses every activity's mean-max curve.
- **Load calibration**: `Library::load_calibration` takes the median
  actual ÷ planned load (clamped 0.5–2) of planned workouts done in the
  previous 180 days, by library workout (≥ 2 matches) else by sport
  (≥ 3); the PMC forecast multiplies planned load by it.
- **PMC forecast**: `pmc` requests take `include_planned`; the service
  (`forecast.rs`) adds planned workouts still to do from today on
  (not done, not skipped), each lens source taking the estimate in the
  model its metric belongs to (`load` Coggan, `load_skiba` Skiba,
  `hrtss`, `trimp`, `session_rpe_load`; custom metrics add nothing),
  times the calibration factor, and marks those days `projected`. The
  PMC tile projects by default (“Project planned workouts”, “Days ahead
  to project”, default 42) and draws projected lines dashed with planned
  load bars tinted and a line at today; tiles saved before keep their
  old behaviour until the setting is ticked.
- **Plan templates** (`harrier-workout` `plan.rs`, `plan_text.rs`,
  `templates.rs`; `029_plans.sql`): phases of weeks with a cycled
  pattern of volume factors (below 1 is a recovery week), weekly slots
  (Monday-based day, optional time, library workout, `fixed` to skip
  progression) and per-load-week volume and intensity changes in %. In
  week w a slot's volume is pattern[w] × (1 + volume%)^n and its
  intensity (1 + intensity%)^n, n = load weeks before w in the phase;
  fixed slots get only the pattern factor. Plan weeks start on Monday.
  Five built-ins (bike base, bike event build, 10 km, polarised run,
  strength maintenance) are written as plan text with `#builtin:` ids.
- **Plans in use** (`training_plan`) keep their own copy of the template
  and its id. Applying lays workouts out from today on (an event and no
  start ends the plan in the event's week). Saving a plan lays it out
  again: its planned workouts from today on that still follow their
  library workout and are not done or skipped are replaced; others stay,
  and a slot whose day already has a kept workout of the same library
  workout is not added again. Deleting a plan removes only the
  replaceable ones. “Save as template” adds a template derived from the
  plan's template; overwriting is allowed only for a custom template.
- The Plan tab opens with **Training plans** (`views/plans/`): plans in
  use with progress, “Make plan” from a template (start date, or end on
  a future race or target event), and the template library. The plan
  editor mirrors the workout editor: phases and slots on the left, plan
  text on the right (synced through `plan_text_print`/`parse`), and a
  strip of week volume factors. Built-in templates open read-only with
  “Save as new template”.
- **Plan checks** (`service/checks.rs`, Review: the thresholds are
  constants there) run over the combined Coggan PMC carried through the
  plan and the planned workouts still to do from today to the end of the
  calendar's range: CTL gain over 8 a week; weekly load above the
  previous week × the planner's `max_ramp_pct`; two days back to back
  with a planned IF ≥ 0.85 and ≥ 30 min; Foster monotony (mean ÷ SD of
  daily load) over 2; weeks of ≥ 3 h with under 70 % of planned time at
  IF ≤ 0.75; days over the planner's availability (or marked
  unavailable); TSB on A/B event days outside −10 to +25.
- **Missed sessions**: planned before today, not done, not skipped. The
  calendar outlines them and lists the last two weeks' with Next free
  day (first day from today with nothing planned that availability
  allows), Shift plan +1 day (it, and later workouts of its plan still to
  do; without a plan, all later unplanned-by-plan ones) and Skip.
- **One planner** (`service/one_planner.rs`): `plan_solve` turns each
  day's planned workouts still to do into a synthetic session template
  (`planned:<ids>`: summed minutes, IF from summed TSS, tags from load
  and sport, one interval at that IF for rides and runs) and fixes the
  day to it; an explicit swap for the day still wins. “Put on calendar”
  turns the latest solve's suggestions (by day or the whole horizon)
  into planned workouts with their own steps (`source = solver`),
  skipping rest days and days that already have planned workouts.
- **Tapers** (`harrier-workout` `taper.rs`, Review: the factors): an
  event's Taper button sets `taper_scale` on its planned workouts still
  to do in the days before — A: 0.75 for days 7–5, 0.6 for 4–2, 0.5
  the day before; B: 0.7 for days 3–2, 0.5 the day before; C: 0.7 the
  day before — which shortens their work steps (own copies too). It is
  set, not multiplied, so applying it again is harmless; Remove taper
  sets 1. A hard planned workout within two days after an A/B race is a
  plan check.
- **Variants** (`030_races_variants.sql`): a library workout can be a
  variant of another (`variant_of`, `variant` label); a variant of a
  variant joins the base's family. Built-ins include indoor rides,
  treadmill runs and a 50 m pool swim. The sidebar lists variants under
  their base; “Make variant…” saves one; a planned workout's editor
  switches between its family's variants, keeping its plan's scales.
- **FIT workouts** (`harrier-workout` `fit.rs`): file_id (type 5),
  workout and workout_step messages, each with its own definition
  (local type 0) since step names vary in length. Targets are resolved
  on the planned date and written as custom ranges: power as watts +
  1000 and HR as bpm + 100 (FIT's convention for absolute values),
  speed in mm/s; RPE and loads are open targets. Repeats are “repeat
  until steps complete” steps; ramps become their range; cadence is the
  secondary target (or the primary without another); reps use duration
  type 29. Checked by reading the files back with `fitparser`. Export
  FIT… is in every workout editor; the calendar's Export FIT… writes the
  shown range's planned workouts still to do into a folder.
- **Calendar feed** (`service/ics.rs`, Planner settings): planned
  workouts and events from `days_back` to `days_ahead` as iCalendar
  (timed workouts with floating local times and their estimated length,
  others all-day; summary with sport, duration and load, ✓ when done;
  the steps as text in the description; skipped ones CANCELLED). Every
  service call that changes planned workouts, plans, tapers, matches,
  events or library workouts calls `plan_changed`, which rewrites the
  file (temp file then rename) when the feed is on — by default
  `harrier-plan.ics` in the library folder; choosing a synced folder
  makes it subscribable from a phone. “Serve” answers any GET on a
  local port (default 8787) with a fresh feed, from localhost only
  unless the LAN box is ticked (then macOS may ask to allow incoming
  connections). A port in use is reported, not fatal.
- **Gym app export** (`service/export.rs`, the openGym… and Liftosaur…
  buttons by each plan): a plan's strength sessions from this week on,
  as on the calendar (edits included, skipped ones left out), become a
  `harrier_core::routine::Programme`; `harrier_workout::lifts` reads each
  workout's steps as lifts (label = exercise, a repeated block = rounds,
  several exercises in one = a superset, rest steps = rest, RIR as RPE
  10 − RIR). Recovery weeks (`PlanSpec::is_recovery_week`: a recovery
  phase or a pattern factor below 1, so tapers too) are deloads.
  - Liftosaur (`harrier_import::liftosaur::program`): the planner's
    `type: "v2"` program file, every week written out as Liftoscript, no
    `progress:` scripts. `VERSION` is the latest migration at the time
    (20261101120000); bump it if Liftosaur rejects the file. Names match
    Liftosaur's built-ins (with equipment, a few aliases); others become
    custom exercises with ids `harrier-<slug>`. Its id comes from the
    plan's name, so a re-import replaces the program.
  - openGym (`harrier_import::opengym::plan`): a format-1 plan file with a
    programme. openGym runs the same routines every week, so routines
    take their sets from the first full week and the programme carries
    each week's RPE (6–10 only) and deloads; the export says so when
    weeks differ. Names match the bundled catalogue (exactly, a few
    aliases, or as the barbell lift); others become custom exercises
    (`hx-<slug>`), which openGym matches to the user's own by name.
    RIR 0 and AMRAP sets are failure sets; varying sets are a pyramid.
  - Neither import has been tried in the apps themselves: the formats
    were read from their sources (Liftosaur's `importexporter.ts` and
    planner types, openGym's `plan-share.js` and `programmes.js`).
- `commands/training.rs` was written without compiling the Tauri crate;
  its `bindings.ts` entries were copied from the `ipc_types` export.

## Testing

- `cargo test` covers every crate but the app; `yarn test` runs
  svelte-check, vitest and a production build.
- Snapshot tests over `activities/`; property tests for the stream codec,
  resampling, LTTB and the PMC; synthetic tests for CP fitting, segments
  (clean pass, reversed, shortcut, partial, dropout, laps) and body CSV.
- Performance budgets (`just perf`), measured here in release mode:
  1000 one-hour files imported with metrics in ~13 s; a 6-hour ride's plot
  data in < 1 ms; a 5-year PMC in ~1 ms.
- Not done: WebdriverIO end-to-end tests (need the macOS app) and
  component tests for MapLibre/gridstack (need WebGL and layout).
