# Notes

Why Harrier is built as it is, and what is open for you to review. This
is not a changelog or a manual: how things work is in the code's docs and
the user docs (`site/`). Add to **For review** when something needs a
decision or a check, and take items out once they are settled.

## For review

- **Check on the Mac** (they could not run where the athletes, page
  bundle scripts and TCX work was done): `just bindings` should leave
  `ui/src/api/bindings.ts` as edited by hand; `just test-ui`; and in the
  app, the Athlete menu's Switch Athlete and the `Harrier-Athlete`
  header through Tauri's IPC (`InvokeMessage::headers`).
- **Athletes not open** keep their watched folders, food tracker and
  Garmin Connect schedule running (their data comes in), but their
  start-up work waits until a client opens them. Is that the split
  wanted?
- **A Garmin key in `GARMIN_PERSONAL_API_KEY`** stands in for every
  athlete's own key (there is nothing to say whose it is), so it suits a
  library with one athlete syncing. Keep it so, or drop it for
  libraries with several athletes?

## Decisions

Decisions that are hard to reverse and were real trade-offs have their
own records in `docs/adr/`:

- [0001](docs/adr/0001-optional-library-server.md) An optional server,
  with the app as its client, and commands defined once in `harrier-api`.
- [0002](docs/adr/0002-bike-maintenance-link.md) Bikes, and the link
  with bike maintenance.
- [0003](docs/adr/0003-equipment.md) Equipment for every sport.
- [0004](docs/adr/0004-streams-stay-as-read.md) Streams stay as read;
  edits, rules and derived channels are layered on load.
- [0005](docs/adr/0005-one-hertz-streams.md) Every stream is 1 Hz, with
  gaps kept as gaps; pool swims are built from their lengths.
- [0006](docs/adr/0006-chart-data-requests.md) Charts get data only
  through data requests.
- [0007](docs/adr/0007-garmin-personal-api.md) Garmin Connect through
  the official Personal API.
- [0008](docs/adr/0008-athletes-per-client.md) Several athletes, each
  client sending the one it has open with every command.

The smaller decisions are below. Thresholds and conventions that matter
in one place are documented beside their code.

### Architecture

- **`harrier-service`** holds the orchestration the CLI, app and server
  share (import, library, metrics cache, jobs, pages), testable without
  Tauri.
- **Files.** Everything lives in `~/Library/Application Support/Harrier/`.
  The library's location (`location.json`) and the Garmin key are not
  library entries, so the library can move, backups never carry the key,
  and resetting a library keeps it. Keep the bundle id reverse-DNS:
  signing and macOS's own folders go by it.
- **PMC is computed on demand** from cached per-activity loads: five
  years take about 1 ms, so a stored daily series was not worth its
  invalidation.
- **Metric caches** are invalidated by a signature of the registry's
  keys and versions and of what the processing rules do to the
  activity's own channels for its sport (so a rule for other sports or
  streams, or one that only flags, leaves it current), and by profile
  edits from their date on. The signature is worked out from the
  current state, not marked on save, so backups, reverts and sport
  edits need no bookkeeping. If processing ever reads more than the
  sport, sub-sport and channels, that belongs in the hash too.
- **Rule changes can wait** (`processing_recompute`): activities only
  a rule change outdated are told apart from stale ones by the
  signature's rules part, so imports and other recomputes skip them
  until a recompute is asked for.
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
- **Unknown FIT fields are kept** under the file's names, so data with
  no built-in channel (running dynamics, Connect IQ fields) can still be
  charted. GoldenCheetah's extra series and per-second `XDATA` (`EXTRA`,
  `DEVELOPER`) are kept under the FIT reader's names for the same
  fields; its other XDATA are events or summaries, not samples.

### Processing and editing

- **Anomaly detectors** (`harrier_metrics::anomalies`) are tuned to flag
  a handful of stretches per activity on the fixtures.
- **Rules resolve field by field from the most specific**: sport +
  sub-sport + stream, sport + stream, stream, sport + sub-sport, sport,
  everything. A stream's rule beats a sport's because settings such as a
  window only make sense per stream.
- **The data editor is a dock below the activity's pages**, not a page,
  so whichever page is shown follows the draft (the page context asks
  for the draft's streams while it is open).
- **Miscounted pool lengths** are flagged and split or merged in Rust
  (`harrier_metrics::lengths`), not in the UI. Nothing is flagged in the
  Forerunner 945 fixture.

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
- **Zone bounds** are percentages of a threshold, of heart rate reserve
  or of CP30, or fixed values, so every zone system the templates cover
  (Friel, 80/20, Coggan, Stryd, Karvonen, Uphill Athlete) fits one model;
  `docs/zones.md` translates their names.
- **AeT and AnT tests** look for the longest steady 40–60 min (HR drift
  of 3.5–5 % suggests AeT) and the hardest 30 min; both are heuristics.
- **Mean-max curves** use a fixed duration grid, so curves over a range
  combine by maximum.

### Interface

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
- **Page bundles carry chart scripts.** The UI lists the files with the
  resolver it loads charts with, so there is one reading of imports; the
  service reads and writes only paths inside the scripts folder. Importing
  shows the code first, a bundled file replaces a different one of its
  path (said in the preview), and `imports.json` entries are merged.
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
