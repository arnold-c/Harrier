# Notes

Why Harrier is built as it is, and what is open for you to review. This
is not a changelog or a manual: how things work is in the code's docs and
the user docs (`site/`). Add to **For review** when something needs a
decision or a check, and take items out once they are settled.

## For review

- **Licence file.** There is no `LICENSE`; the metadata says
  GPL-3.0-or-later (`curl -o LICENSE https://www.gnu.org/licenses/gpl-3.0.txt`).
- **Updater, new in 0.6.0.** Add the `TAURI_SIGNING_PRIVATE_KEY` (and
  `_PASSWORD`) repository secrets before tagging, or the release fails
  at its first step. Untried: the release's `latest.json` and
  `.app.tar.gz` (the bundle path in `release.yml` is Tauri's default),
  the launch check and Check for Updates… (it first finds a release
  with 0.6.1), and installing over an ad-hoc signed app in
  /Applications. `Cargo.lock` was resolved in the sandbox; the Tauri
  crate has not been compiled with the plugin.
- **Signing.** Without the Apple secrets the release workflow lists,
  builds are ad-hoc signed; once they are set, drop the cask's caveats
  and the docs' first-launch note.
- **Release polish.** Credit GeoNames (CC BY 4.0) in an About box, and
  check the Stryd zone percentages against Stryd's current guidance.
- **GoldenCheetah cross-check.** NP, TSS and hrTSS have not been compared
  with GC's exports for the same files (the ski file matches Garmin's own
  NP and TSS).
- **Data processing and editing, new on macOS.** Settings → Data
  handling (Reading files, Processing, Merging), the Edit data grid
  (fill handle, paste, undo, Find anomalies, treadmill helpers) and its
  Lengths tab for pool swims. Watch for: the Mac's Edit → Undo menu item
  taking ⌘Z before the grid; scrolling on a long ride; the summary
  distance after Scale to distance or a length split.
- **Equipment, new on macOS.** Bikes became equipment for every sport
  (ADR 0003; migrations 049 and 050). Check: Settings → Equipment's
  sections (Bike first, link under it); adding shoes or skis; an
  activity header's picker per category; Edit… → Equipment; the filter
  drawer's Equipment dropdown and its Copy as query; Show equipment in
  the activity list; and that the bike link still syncs. `bindings.ts`
  was patched by hand (`Equipment*`, `setActivityEquipment`,
  `equipmentRuleValues(sport)`, `Activity.equipment_ids`).
- **Bike link "ask first", new on macOS.** Settings → Equipment → Bike →
  Bike maintenance → Take bike maintenance's changes: after I approve
  each one. Changes then wait in Bike review as "to approve" (Accept, Decline,
  Accept all, Decline all); check the activity pane's actions show the
  right pair for proposals and conflicts. Migration 048; `bindings.ts`
  was patched by hand (`ReviewKind`, `review`, `asks`, `proposals`,
  `resolveBikeProposals`).
- **Processing rule changes recompute every activity.** Simple and
  correct, but slow on a big library; per-activity invalidation (only
  sports and sub-sports a rule covers) is the next step if it bites.
- **Plugins.** `srcdoc` frames inherit the app's CSP, so it allows
  `'unsafe-inline'` and `blob:` scripts. Serve frames from a custom URI
  scheme before opening plugins to other people.
- **Untried outside the sandbox:** plan exports opened in Liftosaur and
  openGym; a Garmin key from `pass-cli` (`item view` printing one line,
  and its session from the app); a China Garmin account.
- **Not done yet:** GC `PTEST` intervals as test intervals; GC's extra
  series and TCX extensions; multi-athlete UI (the schema is ready);
  page bundles carrying chart scripts; WebdriverIO end-to-end tests.
- **jj debris**, if still there: `jj abandon xozunsmn wrqwopyu`, and from
  earlier work `rsuswlwy zwzmrywt srustlnu 60a653ba 313de026 lllsvlrr
  zylzrsnq ssytkymw uvzpqzty xyrpktto kyozpwlx wqnnsvlx yqllzvsy
  ztxuqtky`. The sandbox mount syncs with a delay, so jj there can read a
  stale operation right after another command.
- **Working in the sandbox.** The Tauri crate and the UI cannot be built
  there (no WebKit; `node_modules` hold macOS binaries), so new commands'
  `bindings.ts` entries are copied by hand from the `ipc_types` export
  (`target/tmp/ipc-types.ts`); run `just bindings` and `yarn test` after.

## Decisions

### Architecture

- **Commands are defined once, in `harrier-api`.** The app's IPC and
  `harrier-server`'s `POST /api/invoke/<command>` call the same
  dispatch, and `tests/bindings.rs` checks `bindings.ts` against it, so
  the app and a served library cannot drift apart.
- **`harrier-service`** holds the orchestration the CLI, app and server
  share (import, library, metrics cache, jobs, pages), testable without
  Tauri.
- **Files.** Everything lives in `~/Library/Application Support/Harrier/`.
  The library's location (`location.json`) and the Garmin key are not
  library entries, so the library can move, backups never carry the key,
  and resetting a library keeps it. Keep the bundle id reverse-DNS:
  signing and macOS's own folders go by it.
- **Charts get data only through data requests**, resolved in one batch
  into a binary envelope (JSON header and raw `f32` arrays), with a
  gap-aware LTTB that keeps first, last, minimum and maximum. Built-in
  charts use the same path as plugins, so plugins can do anything they
  can.
- **PMC is computed on demand** from cached per-activity loads: five
  years take about 1 ms, so a stored daily series was not worth its
  invalidation.
- **Metric caches** are invalidated by a signature of the registry's
  keys and versions (and of non-default processing rules), and by
  profile edits from their date on.
- **Backups are a folder**, not a zip (database via `VACUUM INTO`,
  originals, plugins, chart scripts). Preferences live in the database so
  backups carry them; localStorage only caches them for start-up, apart
  from per-computer sidebar sizes.
- **The app updates itself from Rust** (`updater.rs`): native dialogs,
  no capability or bindings, and it works the same connected to a
  server. It reads `latest.json` from GitHub's latest release, so
  prereleases and drafts are never offered. harrier-server is left to
  Homebrew, and the cask says `auto_updates true`.

### Reading files

- **Streams stay as read.** Everything else is layered on load: saved
  edits (or the editor's draft), then the processing rules (which never
  change an edited sample), then derived channels (`gap_speed`,
  `np_power`, `xpower`). So any setting can change later and any edit be
  taken back. Merges and stacking read the streams with saved edits but
  without rules, so processed values are never stored.
- **1 Hz everywhere**, with gaps up to 25 s filled (GoldenCheetah's
  limit for Garmin's smart recording; it was 15 s) and longer ones left
  as gaps, never zeros. Settable, for files read from then on.
- **Pool swims come from their lengths**, each at its own steady speed,
  as GoldenCheetah builds them. A length runs from its `start_time` for
  its elapsed time, never to its `timestamp`: a Forerunner 945 stamps
  lengths in batches, which made a 1:52/100 m swim read 4:02/100 m.
  `tests/pool_swim.rs` checks a swim against GC's import of the same
  file. Harrier keeps the clock and the watch's laps, where GC lays
  lengths end to end and laps at every rest.
- **`READER_VERSION`** marks what the readers capture; older activities
  are re-read at start-up adding only what is missing, so edits survive.
  Version 3 replaced pool swims' streams, as they were wrong rather than
  incomplete.
- **Recordings.** A hash of each session as read finds the same session
  in another file, as lifting apps' backups repeat their whole history.
- **Matching imports by time, then by streams.** Starts or ends within
  60 s are one session; recordings are compared on shared streams as a
  percentage of the library stream's spread. Within the tolerances (1 %)
  a file is stacked onto the library activity instead of imported. A
  GoldenCheetah start a whole number of half hours off is the same
  session, as GC saves travel rides in the computer's zone.
- **Duplicate scans** keep the edited activity, else a device file over a
  GC export or manual entry; pairs the user decided about are never
  offered again, including after merging one of them.
- **Sub-sports stay FIT names** so imported, edited, threshold and zone
  sub-sports match.
- **Unknown FIT fields are kept** under the file's names; Stryd's
  `Power` fills the power channel only when the file has no native power
  anywhere, never mixed per record.
- **Strength:** RIR counts as RPE 10 − RIR; an openGym set marked to
  failure with no rating is RIR 0, as openGym reads it. A lifting app's
  rated sets beat a watch's counted ones when two recordings meet.
- **Garmin uses the official Personal API** with a key the user makes,
  not the Connect app's sign-in. TLS is rustls with the system's trust
  store, as the host needs TLS 1.3 and macOS's native TLS stops at 1.2. A
  key can come from `$GARMIN_PERSONAL_API_KEY` or a command (for password
  managers); harrier-server refuses setting a command, since a page could
  then run programs there.

### Processing and editing

- **Anomalies are flagged, not fixed**, by default; nothing is smoothed.
  Detectors: limits per sport, jumps, Hampel spikes (runs over 3 s are
  efforts; power and cadence only upwards, as they drop to zero when
  coasting), stuck values, short dropouts (power only while pedalling),
  distance going backwards, GPS points off the track, speed against
  distance, and HR locked to cadence. The thresholds are in
  `harrier_metrics::anomalies`; on the fixtures they flag a handful of
  stretches per activity.
- **Rules resolve field by field from the most specific**: sport +
  sub-sport + stream, sport + stream, stream, sport + sub-sport, sport,
  everything. A stream's rule beats a sport's because settings such as a
  window only make sense per stream.
- **Edits are an overlay** (a mask and values per stream) saved or as a
  draft; the draft is complete in itself, so Save and Discard are one
  step each. Saving updates the activity's distance when distance was
  edited, and re-reading the file keeps edits.
- **The data editor is a dock below the activity's pages**, not a page,
  so whichever page is shown follows the draft (the page context asks
  for the draft's streams while it is open).
- **Miscounted pool lengths**: about 1.7× the time of the swum lengths
  around it (and 1.5× the strokes, when counted) is a missed turn, 0.6×
  an extra one; a slow length with its usual strokes is a pause. Nothing
  is flagged in the Forerunner 945 fixture. Splits and merges are worked
  out in Rust, not repeated in the UI.

### Merging

- **Stack** aligns recordings of one session by correlating up to three
  shared channels (a match near the clocks' offset wins over a slightly
  better one elsewhere, as repeated intervals look alike); **Extend**
  joins parts in order. Each stream comes from one part.
- **Regular laps** (matching distances or times) are rebuilt over the
  whole merge; otherwise a part's laps are kept.
- **Library parts are kept as copies by default**, so a merge can be
  undone; they count twice in the PMC until deleted, and a toast says so.

### Metrics

- **TSS** uses recorded seconds with power; bikes use FTP, falling back
  to CP. **`load`** takes TSS, rTSS or hrTSS by the athlete's zone
  priority per sport (default power, pace, HR).
- **Skiba's metrics**: GOVSS has no kinetic term, and frontal area comes
  from weight and height (1.75 m when unset).
- **Zone bounds** are percentages of a threshold, of heart rate reserve
  or of CP30, or fixed values, so every zone system the templates cover
  (Friel, 80/20, Coggan, Stryd, Karvonen, Uphill Athlete) fits one model;
  `docs/zones.md` translates their names.
- **AeT and AnT tests** look for the longest steady 40–60 min (HR drift
  of 3.5–5 % suggests AeT) and the hardest 30 min; both are heuristics.
- **Mean-max curves** use a fixed duration grid, so curves over a range
  combine by maximum.
- **Custom Rhai metrics** have no clock, file or network access and a
  20 M operation limit.

### Interface

- **No `prompt`, `confirm` or `alert`**: the macOS web view answers
  `prompt` with null and shows `confirm` unreliably, so the UI asks
  through `lib/ask.ts`.
- **Drag and drop uses pointer events**, as Tauri's window file drop
  (for importing) swallows HTML5 drag and drop.
- **Settings is a dialog** whose search filters the rendered sections,
  so new settings are searchable without an index. **Data handling**
  holds how recordings become an activity's data wherever they came
  from; Import keeps getting files in.
- **Shortcuts are physical keys** (`KeyboardEvent.code`, also Tauri's
  accelerator syntax) with scopes, so one chord can do different things
  on different tabs. The menu owns ⌘Z, so page undo and the editor's
  undo handle it themselves.
- **Page grids float**: tiles stay where they are put, so resizing from
  a top or left edge keeps the other edge.
- **Chart scripts** load from blob URLs, which cannot resolve relative
  imports, so `ui/src/scripts/modules.ts` resolves imports itself; URLs
  are refused (no network).
- **Places** are offline (GeoNames places of 1000+ people): the nearest
  populated place, not the containing city, so boroughs keep their
  names. City boundaries would need an online geocoder, which sends
  locations off the computer.

### Training plans

- **The workout text format is parsed and printed only in Rust**, and
  the printer keeps the first spelling that reads back exactly, so text
  and the step editor never disagree.
- **Planned workouts follow their library workout** until edited for
  the day; saving a library workout first freezes past and done planned
  workouts, so history does not change.
- **Feedback to the capacity model**: a planned power step met gives CP a
  floor, and one missed at RPE ≥ 8 a ceiling.
- **Thresholds that are judgement calls** live as constants: plan checks
  (`service/checks.rs`), taper factors (`harrier-workout/taper.rs`) and
  load calibration (median actual ÷ planned, clamped 0.5–2).
- **FIT workouts** write absolute power as watts + 1000 and HR as bpm +
  100, FIT's convention for absolute targets.
