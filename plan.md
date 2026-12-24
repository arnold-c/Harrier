# Training Log App — Build Outline (Rust + Tauri)

Dec 7, 2026 · @CA

## Goals and scope

The app is a macOS desktop replacement for GoldenCheetah built for mixed endurance and strength training. Its page and chart system is user-extensible from the first release, because the built-in views are defined in the same format users edit.

**Release 1: daily driver**

- Import FIT, GPX and TCX files by drag-and-drop, menu, or a watched folder
- Activity list with search and sport filter
- Activity plots for heart rate, speed, power, elevation and cadence, shown stacked or combined, with a shared crosshair and range selection
- Calendar with month and week views
- Notes on activities and on days
- Body metrics, weight first: daily entry and CSV import, used for W/kg and other normalised metrics
- Athlete profile with dated thresholds and training zones for heart rate, cycling power and running power
- Page and tile layout engine, with the built-in pages stored as layout JSON

**Release 2: load and strength**

- Metrics registry, PMC for bike, run, lifting and combined, and mean-max curves
- Season overview: seasons defined by dates, event markers, and a season selection that filters every chart and table
- Critical power fitting per sport, from a season's activities or only its test efforts, with proposed 5-zone sets
- Liftosaur import and strength progression charts
- Importer for an existing GoldenCheetah library
- Configurable chart types, and custom metrics written in a script

**Release 3: maps and segments**

- Route maps coloured by any channel and linked to the plots
- User-defined segments with automatic effort matching and progression charts

**Release 4: open to other users**

- Sandboxed chart plugins, page export and import, signed and notarised builds, auto-update

**Not in scope at first:** live device recording over ANT+ or Bluetooth, cloud sync, training plans, and Windows or Linux builds. Tauri leaves the last of these open for later.

## Tech stack

Rust handles parsing, storage, metrics and geometry. The web view handles only drawing and interaction. The domain crates do not depend on Tauri, so you can test them on their own and reuse them in a CLI.

| Layer | Choice | Why |
| --- | --- | --- |
| App shell | Tauri 2 | Rust backend, WKWebView on macOS, small native .app bundle |
| Typed IPC | [tauri-specta](https://github.com/specta-rs/tauri-specta) (v2) | Generates TypeScript types and invoke wrappers from Rust commands and events |
| Database | SQLite via `rusqlite` (bundled) + `rusqlite_migration` | Single file, fast, easy to back up |
| Stream storage | Columnar `f32` arrays, zstd-compressed, in SQLite blobs | Compact and quick to load one channel at a time |
| FIT | `fitparser` | Mature parser with serde output |
| GPX, TCX | Your own readers on `quick-xml` | Existing crates skip the extensions that hold HR, cadence and power |
| CSV | `csv` | Liftosaur and other exports |
| Time | `chrono` + `chrono-tz` | UTC storage, local display |
| Geometry | `geo` + `rstar` | Simplification, distances, spatial index for segments |
| Custom metrics | [Rhai](https://github.com/rhaiscript/rhai) | Sandboxed embedded scripting with Rust-like syntax |
| File watching | `notify` | Auto-import folder |
| Frontend build | TypeScript + Vite | Fast dev loop, works with Tauri out of the box |
| UI framework | Svelte 5 (or Solid) | Small runtime, works well with d3 owning the chart's own DOM |
| Charts | d3 v7 (scales, axes, zoom, brush) drawing to SVG + canvas | Your default; canvas for dense lines, SVG for axes and labels |
| Tile layout | gridstack.js | Drag, resize and save chart tiles on user pages |
| Maps | MapLibre GL JS | Vector maps, GeoJSON lines, gradient colouring |
| Markdown notes | markdown-it | Render notes; store plain text |

## Repository layout

Use one Cargo workspace. The six `tl-*` library crates hold all domain logic and have no Tauri dependency. The Tauri crate is a thin layer of commands over them.

```text
trainlog/
  Cargo.toml                  workspace
  crates/
    tl-core/      domain types, units, ids, Streams, errors
    tl-import/    fit.rs, gpx.rs, tcx.rs, liftosaur.rs, normalise.rs, dedupe.rs
    tl-store/     migrations, repositories, stream codec (zstd)
    tl-metrics/   metric registry, built-ins, mean-max, PMC, strength, rhai host
    tl-geo/       simplification, route bounds, segment matching
    tl-query/     the data-request resolver that every chart goes through
  app/src-tauri/
    src/main.rs   builder, plugins, specta export
    src/commands/ import.rs, activity.rs, calendar.rs, metrics.rs, layout.rs, segments.rs, plugins.rs
    src/watcher.rs, src/jobs.rs   background import and recompute queue
    capabilities/default.json
    tauri.conf.json
  ui/src/
    app/          shell, tabs, routing, keyboard shortcuts
    api/          bindings.ts (generated) + thin wrappers
    state/        context store: athlete, season + date range, selected activity, selection
    layout/       page model, grid editor, JSON schema validation
    charts/       built-in chart types, each implementing ChartType
    plugins/      plugin host, sandboxed iframe, postMessage bridge
    views/        activities/, overview/, calendar/, segments/, settings/
    map/          MapLibre wrapper
  schemas/        page.schema.json, chart-plugin.schema.json, data-request.schema.json
  fixtures/       real FIT, GPX, TCX and Liftosaur files + expected outputs
  xtask/          dev tasks: regenerate bindings, seed database, bundle
```

A small `tl-cli` binary over the same crates is worth adding early. It can bulk-import a folder or dump an activity's metrics, which is faster than going through the UI while you build parsers.

## Data model

Store everything in SI units and UTC, and keep each original file so any activity can be re-parsed when a parser improves. Include an `athlete_id` on every table from the start, even with one user, because adding it later is a painful migration.

| Table | Key columns | Notes |
| --- | --- | --- |
| `athlete` | id, name, sex, birth\_year, default\_weight\_kg, units\_pref | One row now; ready for several later |
| `activity` | id, athlete\_id, start\_utc, tz\_offset\_s, sport, sub\_sport, name, duration\_s, moving\_s, distance\_m, ascent\_m, device, file\_hash, source\_path, rpe, notes\_md, manual, is\_test | Summary row; `manual` = entered without a file |
| `stream` | activity\_id, channel, sample\_hz, codec, data BLOB | One row per channel: time, distance, lat, lon, alt, hr, speed, power, cadence, temp, grade, moving mask |
| `lap` | activity\_id, idx, start\_s, end\_s, trigger | From the file or user-split |
| `test_interval` | activity\_id, start\_s, end\_s, duration\_s, avg\_power, avg\_speed | Maximal efforts inside a test activity, used for CP fitting |
| `exercise` | id, name, aliases, primary\_muscles, equipment | Canonical names for strength work |
| `strength_set` | activity\_id, exercise\_id, set\_idx, reps, load\_kg, rpe, rir, warmup, duration\_s | One row per set |
| `body_metric` | athlete\_id, measured\_at, kind, value, unit, source | kind = weight, body\_fat, resting\_hr, hrv, sleep\_h, or user-defined; source = manual or CSV file |
| `threshold` | athlete\_id, sport, sub\_sport, kind, value, valid\_from, source | kind = ftp, cp, w\_prime, run\_cp, lthr, max\_hr, rest\_hr, threshold\_pace; source links to a CP fit when it came from one |
| `zone_set` | athlete\_id, sport, sub\_sport, kind, anchor, bounds\_json, names\_json, valid\_from, source | kind = hr, power or pace; bounds are % of the anchor threshold in effect |
| `metric_value` | activity\_id, metric\_key, value, metric\_version | Cache; stale when the version, a threshold, a zone set or a weight entry changes |
| `mean_max` | activity\_id, channel, data BLOB | Per-activity best-effort curves |
| `cp_fit` | id, athlete\_id, sport, sub\_sport, season\_id, source\_mode, model, window\_s, cp, w\_prime, pmax, r2, see, points\_json, created\_at | Every fit is kept, so a saved threshold can show where it came from |
| `season` | id, athlete\_id, name, kind, start\_date, end\_date, parent\_id, colour | kind = season, block or phase; `parent_id` nests blocks in a season |
| `event` | id, athlete\_id, date, name, kind, priority, sport, activity\_id, notes | kind = race, target, test, illness, travel or other; priority A, B or C |
| `custom_metric` | key, name, unit, sports, script, version | User Rhai metrics |
| `day_note` | athlete\_id, date, text, tags | Sleep, illness, travel |
| `segment` | id, name, sport, polyline BLOB, start\_gate, end\_gate, length\_m, gain\_m | Gate = point + radius + bearing |
| `segment_effort` | segment\_id, activity\_id, start\_s, end\_s, elapsed\_s, avg\_speed, avg\_power, avg\_hr, vam | Filled by the matcher |
| `page` | id, tab, name, ord, spec\_json, builtin, schema\_version | User and built-in layouts |
| `plugin` | id, version, manifest\_json, enabled, path | Installed chart plugins |
| `activity_fts` | FTS5 over name and notes | Full-text search |

**Resampling decision:** convert every activity to 1 Hz on import. Mark gaps with a `moving` mask, not zeros. Metrics, plots and segment matching then share one time base, and the original file is still kept for full-resolution work.

**File store:** `~/Library/Application Support/Harrier/originals/<hash[0..2]>/<hash>.<ext>`.

## Import pipeline

Every format is converted into one `RawActivity` type before anything else runs, so the normalising, deduplication and storage code is written once.

1. **Detect the format** from the magic bytes rather than the extension: `.FIT` at bytes 8 to 11, or an XML root of `gpx` or `TrainingCenterDatabase`. Unwrap `.gz` first, since Strava bulk exports gzip their files.
2. **Parse:**
   - FIT with `fitparser`: the `record`, `lap`, `session`, `sport`, `device_info` and `set` messages. Strength sets from a watch go into `strength_set`.
   - GPX with a streaming `quick-xml` reader: `trkpt` with lat, lon, `ele` and `time`, plus Garmin `TrackPointExtension` (`hr`, `cad`, `atemp`) and the common power tags (`power`, `pwr:PowerInWatts`).
   - TCX with `quick-xml`: `Lap`, `Trackpoint` (`Time`, `Position`, `AltitudeMeters`, `DistanceMeters`, `HeartRateBpm/Value`, `Cadence`), and the `TPX` extension for `Speed` and `Watts`.
3. **Normalise:** convert units, store UTC with the local offset (from the FIT `local_timestamp`, or from the first GPS point's time zone), and resample to 1 Hz. Fill in missing channels: distance from GPS, speed from distance, and grade from smoothed altitude. Drop HR spikes and GPS jumps beyond a speed limit for the sport.
4. **Deduplicate:** an identical file hash is skipped. A start time within 60 s, the same sport and a duration within 5% marks a likely duplicate, and the UI asks whether to skip, replace or merge.
5. **Persist** the activity, streams, laps and sets in one transaction, and copy the original file into the file store.
6. **Queue jobs** to compute metrics and match segments, reporting progress through a `jobs://progress` event.

**Entry points:** drag-and-drop onto the window, File → Import, and a watched folder (`notify`) for exports that sync from your phone.

**Liftosaur:** the CSV has one row per set. Group the rows by workout start time into one `strength` activity each, map exercise names through `exercise.aliases`, and keep RPE. The API can replace the CSV later.

**Body metrics CSV (release 1):** pick a file, see the first 20 rows, and map columns to a date, an optional time, and one or more metric kinds with their units (kg or lb, % body fat). Rows for a date and kind that already exist are skipped or overwritten, as you choose. The mapping is saved per source, so a repeat export from the same scale or app imports in one step.

**GoldenCheetah library (release 2):** GC keeps each activity as a `.json` file under the athlete's `activities/` folder. An importer for that folder brings your whole history over, including GC's notes and RPE fields.

## Metrics engine

Built-in metrics and user-written ones go through the same registry, so charts, filters and the PMC can use any metric without special cases.

```rust
pub trait Metric: Send + Sync {
    fn key(&self) -> &'static str;          // "np", "tss", "tonnage"
    fn unit(&self) -> Unit;
    fn sports(&self) -> &[Sport];           // empty = all
    fn depends_on(&self) -> &[&'static str];
    fn version(&self) -> u32;               // bump to invalidate the cache
    fn compute(&self, ctx: &ActivityCtx) -> Option<f64>;
}
```

`ActivityCtx` gives a metric lazy access to the streams, laps, sets, thresholds in effect on the activity's date, and the metrics it depends on. The registry sorts metrics by dependency once at startup.

| Group | Metrics | Needs |
| --- | --- | --- |
| Basics | duration, moving time, distance, ascent (with hysteresis), averages and maxima of every channel | Streams |
| Bike | NP, IF, TSS, VI, work (kJ), W′ balance, time in power zones | FTP or CP, W′, bike power zones |
| Run | NGP (grade-adjusted pace), rTSS from pace, power TSS from running power, time in power zones | Threshold pace, run CP, run power zones |
| Heart rate | TRIMP, hrTSS, time in HR zones | LTHR, max and resting HR, HR zones |
| Normalised | average and NP in W/kg, work in kJ/kg, peak W/kg by duration, run power W/kg | Weight on the activity date |
| Strength | session-RPE load, tonnage, hard sets per muscle group, e1RM per exercise, e1RM ÷ body weight | Sets, RPE, weight |
| Curves | mean-max for power, HR and speed, in watts or W/kg | Streams, weight |

**TSS** follows the standard definition, with s = duration in seconds:

```latex
\mathrm{TSS} = \frac{s \cdot \mathrm{NP} \cdot \mathrm{IF}}{\mathrm{FTP} \cdot 3600} \times 100, \qquad \mathrm{IF} = \frac{\mathrm{NP}}{\mathrm{FTP}}
```

**PMC:** each “lens” (bike, run, lifting, combined) sums its load per day, then applies exponentially weighted averages. CTL uses τ = 42 days and ATL τ = 7 days, both settable:

```latex
\mathrm{CTL}_t = \mathrm{CTL}_{t-1} + \left(L_t - \mathrm{CTL}_{t-1}\right)\left(1 - e^{-1/\tau}\right), \qquad \mathrm{TSB}_t = \mathrm{CTL}_{t-1} - \mathrm{ATL}_{t-1}
```

Store the daily series. When an activity or threshold changes, recompute only from that date onward.

**Lifting in the combined PMC:** session-RPE (RPE × minutes) is not in TSS units. Apply a user-set scale factor, default 1.0, so the weighting is visible and adjustable rather than hidden. The strength charts use tonnage, hard sets and e1RM directly.

**What a metric sees:** `ActivityCtx` resolves the thresholds, zone sets and body weight in effect on the activity's date (rules in the next section). Editing any of them marks later activities' dependent metrics as stale, and a background job recomputes them and the PMC from that date onward.

## Athlete profile: body metrics, thresholds and zones

Weight, thresholds and zones are all dated records, not single settings. Every metric is calculated with the values that applied on the day of the activity, so improving your FTP in March does not rewrite January's TSS.

**Body metrics (release 1)**

- Kinds: weight first, then body fat, resting HR, HRV and sleep hours, plus user-defined kinds with their own unit.
- Entry: a quick weight field on the Athlete tab, and the same field in the calendar's day panel.
- Import: the body-metrics CSV import in the import pipeline section.
- Charts: a weight trend tile with an optional 7-day average, and every body metric available to chart builders through a `body-metrics` data request.

**Which weight an activity uses:** the latest entry on or before the activity date, falling back to the profile's default weight. The value used is stored with the activity's metrics, so W/kg can always be traced back to its source.

**Normalised metrics:** average and NP power in W/kg, CP and FTP in W/kg over time, mean-max curves with a watts or W/kg toggle, running power in W/kg, work in kJ/kg, and relative strength (e1RM ÷ body weight).

**Thresholds and zones (release 1)**

- The Athlete tab shows a timeline per sport: bike power, run power, and HR, with separate HR sets for bike and run because LTHR usually differs between them.
- A zone set has a sport, an optional sub-sport (for example an indoor trainer), a kind (HR, power or pace), its anchor threshold, boundaries as % of that anchor, zone names, and a valid-from date. Activities use the sub-sport set when one exists, otherwise the sport's set.
- Zone sets can be entered by hand, or proposed from a CP fit (next section) and edited before saving.
- **Effect on the PMC:** TSS and IF use the bike anchor in effect on the activity date. Running power TSS uses running CP, and hrTSS and time in zones use the HR set. Saving a new threshold or zone set recomputes affected activities and the PMC from its valid-from date onward.

## Season overview, events and critical power

As in GoldenCheetah, selecting a season sets the shared date range, so every chart and table on the Overview tab follows it. The season pane is also where you fit critical power and propose zones (release 2).

**Season pane** (left side of the Overview tab, like the activity list)

- **Seasons:** a name, a start and end date, a kind (season, block or phase) and a colour. Blocks can sit inside a season. Rolling ranges such as “last 6 weeks” and “all time” sit alongside the named seasons.
- **Selecting a season** puts its id and dates into the context store. Every tile re-requests its data, and tables and activity filters narrow to the season.
- **Events:** a date, name, kind (race, target, test, illness, travel or other), priority (A, B or C), sport and notes. Every chart with a time axis draws them as labelled vertical lines through the `annotations` data request. Future targets are dashed and past events solid.
- **Linking:** once a race or test has happened, link the event to its activity, and the line opens it.

**Fitting critical power**

1. In the season pane choose **Fit CP**, then the sport (bike power or run power) and an optional sub-sport.
2. Choose the data source:
   - **All activities:** the season's mean-max curve for that sport and sub-sport, so only best efforts are used. Points from rides that were not all-out can be excluded by clicking them.
   - **Test efforts only:** activities marked as tests, using their test intervals. You mark an interval from a lap, or from a range brushed on the plot, and it stores the duration and average power.
3. Choose the model and window: the 2-parameter model by default, with a 3-parameter option. The default window is efforts of 2 to 20 minutes.
4. Fit, and see the curve with the points used and excluded, CP, W′ (and Pmax for 3-parameter), R² and the standard error. Warnings appear for fewer than three efforts or no effort of 12 minutes or longer.
5. **Save as threshold** stores CP and W′ with a valid-from date (the latest test date by default) and a link back to the fit.
6. **Propose zones** fills a 5-zone set from the new CP using the template below. You edit it, then save it as a dated zone set.

The 2-parameter model in its power and its linear work form, with t = effort duration:

```latex
P(t) = \mathrm{CP} + \frac{W'}{t}, \qquad W(t) = \mathrm{CP} \cdot t + W'
```

**Why those defaults:** the hyperbolic model is [known to behave unrealistically](https://link.springer.com/article/10.1007/s00421-023-05274-5) for efforts under about 2 minutes or over about 15 minutes. In [one comparison of protocols](https://pubmed.ncbi.nlm.nih.gov/29203319/), CP came out considerably too high when every trial lasted under 10 minutes. Models that included two trials of 12 to 20 minutes agreed well with the reference method, and the 3-parameter model was the most accurate.

**Proposed zones from CP** (templates are stored as editable data; users can add their own, such as a 7-zone set):

| Zone | Bike power, % CP | Run power, % CP |
| --- | --- | --- |
| Z1 | under 55 | under 80 (Easy) |
| Z2 | 55–75 | 80–90 (Moderate) |
| Z3 | 75–90 | 90–100 (Threshold) |
| Z4 | 90–105 | 100–115 (Interval) |
| Z5 | over 105 | over 115 (Repetition) |

The bike template follows Coggan's levels 1 to 4, with levels 5 to 7 merged into Z5 and CP as the anchor. The run template follows [Stryd's five zones](https://help.stryd.com/en/articles/6879862-my-first-few-runs-with-stryd), where the top of Threshold is CP. Check its percentages against Stryd's current guidance before release. HR zones cannot be derived from a power curve, so they come from LTHR or max HR through their own template.

## Tauri command API

The UI never touches SQLite or files directly. Every command is annotated with `#[specta::specta]`, and `ui/src/api/bindings.ts` is regenerated on each debug build, so a Rust signature change becomes a TypeScript compile error.

| Command | Arguments | Returns |
| --- | --- | --- |
| `import_files` | paths | job id; progress arrives as `jobs://progress` events |
| `list_activities` | date range, sports, text query, tests only | `Vec<ActivitySummary>` |
| `get_activity` | id | summary, laps, metrics, sets, test intervals, notes |
| `get_streams` | id, channels, x axis (time or distance), max\_points, window | columnar arrays as raw bytes |
| `range_stats` | id, from, to | averages, NP, W/kg, ascent, VAM for the selection |
| `update_activity` | id, patch (name, sport, rpe, notes\_md, is\_test) | updated summary |
| `test_intervals_*` | add from lap or range / delete | test interval rows |
| `create_manual_activity` | date, sport, duration, rpe, notes | id |
| `get_calendar` | from, to | per day: activities, load by sport, weight, events |
| `upsert_day_note` | date, text, tags | — |
| `body_metrics_*` | list / upsert / delete | dated values |
| `body_csv_preview` | path | first rows, detected columns, saved mapping if any |
| `body_csv_import` | path, column mapping, on-conflict rule | rows added, skipped, overwritten |
| `resolve_requests` | `DataRequest[]` | data for each request (the chart data path, in the extensibility section) |
| `thresholds_*` | list / upsert / delete | threshold rows |
| `zone_sets_*` | list / upsert / delete / propose from CP | zone sets |
| `seasons_*`, `events_*` | list / upsert / delete | seasons, events |
| `fit_cp` | sport, sub-sport, season, source (all or tests), model, window, excluded points | CP, W′, Pmax, fit statistics, points used |
| `get_route` | id, tolerance\_m | GeoJSON line + per-point index |
| `segments_*` | create from range / list / efforts / rematch | segment, efforts |
| `pages_*` | list by tab / save / delete / export / import | page specs |
| `custom_metrics_*` | validate / save / delete | diagnostics, metric key |
| `plugins_*` | list / install from folder / enable / disable | manifests |

**Large arrays:** return streams as raw bytes through `tauri::ipc::Response` instead of JSON, and wrap them in `Float32Array`s on the UI side. A 4-hour ride at 1 Hz is about 14,400 samples per channel, and JSON encoding of several channels is noticeably slow.

**Long work** (imports, recomputes, segment matching) runs on a job queue in a background thread. The command returns a job id at once, and progress arrives as events, so the window never freezes.

**Capabilities:** `capabilities/default.json` allows the main window only the app's own commands and the dialog and fs-scope plugins it needs. Plugin iframes get no IPC access at all.

## Frontend architecture

Charts never call each other or the backend directly. They read from a shared context store and ask the host for data, which is what makes linked plots and user charts work the same way.

**Tabs**

- **Activities:** the activity list on the left, and pages for the selected activity on the right (Summary, Plots, Laps, Sets, Map, plus user pages). “Mark as test” and test intervals live here.
- **Overview (season overview):** the season pane on the left (seasons, events, CP fitting) and date-range pages on the right (PMC, weekly volume, mean-max and CP curve, strength progression, weight trend, plus user pages). Selecting a season filters every chart and table.
- **Calendar:** month and week views.
- **Segments:** release 3.
- **Athlete:** body metrics (entry, CSV import, trend), and the timeline of thresholds and zone sets. Profile details and zone priorities are in an athlete settings dialog, also reached from an Athlete menu.
- **Settings** (a dialog over the app, not a tab, with a tab per area and a search): units, data folder, map tiles, plugins.

**Context store** (Svelte stores): athlete, selected season and its date range, selected activity, x-axis mode, the selection range from the brush, the hover position, and theme and units. Every chart receives the context and subscribes to the parts it cares about.

**Chart contract.** Built-in charts implement the same interface as plugins, so user charts are first-class from day one:

```ts
export interface ChartType<C> {
  id: string;                       // "activity-series", "pmc", "plugin:me.hrv-trend"
  name: string;
  scope: "activity" | "overview" | "both";
  configSchema: JSONSchema;         // drives the settings form
  defaultConfig: C;
  requests(config: C, ctx: ChartContext): DataRequest[];
  mount(el: HTMLElement, data: DataResult[], config: C, ctx: ChartContext): ChartInstance<C>;
}

export interface ChartInstance<C> {
  update(data: DataResult[], config: C): void;
  resize(width: number, height: number): void;
  destroy(): void;
}

export interface ChartContext {
  units: Units; theme: Theme;
  hover: Readable<number | null>;   // x position shared across charts
  selection: Readable<[number, number] | null>;
  setHover(x: number | null): void;
  setSelection(range: [number, number] | null): void;
  openActivity(id: string): void;
}
```

The host calls `requests()`, sends them in one `resolve_requests` call, then calls `mount()` or `update()`. A chart is written once and works on any page.

**Activity plots (release 1)**

- **Stacked or combined:** a toggle switches between stacked panels (one per channel, sharing the x axis) and a combined view (chosen channels overlaid in one panel, each with its own y axis). Dragging a channel between panels regroups them, and the arrangement is saved in the tile's config.
- The x scale switches between time and distance for every panel at once.
- Lines are drawn on `<canvas>` using d3 scales. Axes, lap bands and labels are SVG on top.
- Power and HR panels can shade the zones in effect on the activity date, and the power panel has a watts or W/kg toggle.
- Hovering sets the shared hover position, so every panel and the map show a crosshair.
- Brushing sets the selection; the summary strip calls `range_stats` and shows the numbers. “Add as test interval” is offered on the selection for test activities.
- `d3-zoom` changes the visible window, and the host re-requests streams for that window at higher resolution (LTTB downsampling in Rust).
- Smoothing is a per-tile setting: any whole number of seconds (0 for none), with common values suggested. Gaps draw as breaks, never as drops to zero.

**Theming:** CSS variables that follow macOS light and dark mode through `prefers-color-scheme`. Plugins receive the same variables.

## Extensibility: user pages, charts and metrics

Users can extend the app at four levels, each needing more skill than the last. Everything at every level is saved as files that can be exported and shared.

&#91;embedded content: chart data path · 3 kinds of chart, 1 command\]

Built-in charts use the same path as plugins, so anything a built-in chart can show, a plugin can show too.

**1. Arrange.** A page is a JSON document: the tab, a name, and a grid of tiles. Each tile has a chart type, its config and a grid position. Users add pages to the Activities and Overview tabs, then add, move and resize tiles with gridstack. Built-in pages are the same JSON, marked `builtin`. Editing one saves a user copy, and “Reset to default” restores it.

```json
{
  "schema": 1,
  "tab": "overview",
  "name": "Strength block",
  "tiles": [
    { "x": 0, "y": 0, "w": 12, "h": 4, "chart": "pmc",
      "config": { "lenses": ["bike", "lift"], "range": "block" } },
    { "x": 0, "y": 4, "w": 6, "h": 4, "chart": "metric-trend",
      "config": { "metric": "tonnage", "agg": "week", "sports": ["strength"] } },
    { "x": 6, "y": 4, "w": 6, "h": 4, "chart": "strength-progress",
      "config": { "exercise": "back-squat", "measure": "e1rm" } }
  ]
}
```

**2. Configure.** A few generic chart types cover most of what GC users build in its chart settings, with no code:

- **Activity series:** any channels, x by time or distance, smoothing, zones shaded
- **Metric trend:** any metric, aggregated by day, week or month, filtered by sport, with an optional rolling average
- **Scatter:** metric against metric, coloured by sport or date
- **Distribution:** time in zones, or a histogram of any channel
- **Table:** chosen metrics for activities in range, sortable

**3. Compute.** Custom metrics are short Rhai scripts that run once per activity in Rust. Their results are cached like built-ins, so they appear in every chart, filter and table, and can be chosen as a PMC load source. The script gets read-only helpers and nothing else: no file, network or clock access, plus an operation limit so a bad loop cannot hang the app.

```rust
// Minutes above 90% of FTP (streams are 1 Hz)
let ftp = threshold("ftp");
let p = channel("power");
p.filter(|w| w > 0.9 * ftp).len().to_float() / 60.0
```

**4. Code.** A chart plugin is a folder holding `manifest.json` and an ES module that exports a `ChartType`. It runs in an `<iframe sandbox="allow-scripts">` without `allow-same-origin`, with a CSP that blocks network access. It talks to the host only through `postMessage`: it declares data requests and receives the results. The host injects its own copy of d3 and the theme variables, so plugins work offline.

```json
{
  "id": "me.hrv-trend",
  "name": "HR drift by week",
  "version": "0.1.0",
  "apiVersion": 1,
  "scope": "overview",
  "entry": "index.js",
  "requests": ["metric-series"]
}
```

**Data requests** are the stable vocabulary that every chart, built-in or plugin, uses. They are documented in `schemas/data-request.schema.json`:

| Kind | Parameters | Returns |
| --- | --- | --- |
| `streams` | activity, channels, x axis, window, max\_points, units (watts or W/kg) | columnar arrays |
| `metric-series` | metric, aggregation, sports, date range | dates + values |
| `activities` | filter, metric columns | rows |
| `pmc` | lens, date range, time constants | CTL, ATL, TSB per day |
| `mean-max` | channel, scope (activity, range, season), units | duration → value curve |
| `cp-fit` | fit id, or the latest fit for a sport and season | CP, W′, model curve, points used |
| `sets` | exercise, date range | set rows |
| `body-metrics` | kinds, date range, smoothing | dated values |
| `zones` | sport, kind, date range | zone sets with their valid-from dates |
| `annotations` | date range, tags, event kinds | day notes, events, season boundaries |
| `route` | activity | GeoJSON |
| `segment-efforts` | segment | effort rows |

**Sharing:** “Export page” writes a `.tlpage` zip containing the page JSON, any custom metrics it uses and the ids of plugins it needs. Import checks it against the schemas, lists what it will add, and asks before installing anything.

**Rules to set on day one**

- Put a `schema` version on every page, plugin manifest and request, with migration functions in the UI.
- Built-in charts may not call `invoke` directly; they go through `resolve_requests` like plugins. That keeps the plugin API complete.
- Requests are read-only. Plugins never write to the database.

## Calendar and notes

The calendar is built from one `get_calendar(from, to)` call. Notes are plain Markdown text stored in SQLite and indexed for search.

**Calendar**

- Month view by default, plus a week view. Weeks start on Monday, with a setting to change it.
- Each day shows its activities as chips coloured by sport, with duration and load, and a small bar of the day's total load.
- Events (races, targets, tests) appear on their day, with A-priority targets highlighted.
- A totals column per week shows time, distance and load by sport, including lifting sets and tonnage, plus the week's average weight.
- Clicking a chip opens the activity. Clicking a day opens a day panel with the weight field, other body metrics, the day note and “Add manual activity” (sport, duration, RPE, notes) for sessions with no file.
- A note icon appears on days with a day note.

**Notes**

- **Activity notes:** a Markdown field on the Summary page, saved as you type with a short debounce, and rendered with markdown-it.
- **Day notes:** free text with tags such as `sick`, `travel` and `poor-sleep`, which explain dips in training better than activity notes do.
- **Search:** from ⌘K, activities matched as the activity list's plain-text search does (name, notes, workout code, sub-sport, keywords, places, group name), and FTS5 over day notes.
- **On charts:** tagged day notes become optional markers on the PMC and trend charts, served as an `annotations` data request so plugins can show them too.

## Training plans

Manual plans and the adaptive planner share one calendar of planned workouts. A workout is a definition; a planned workout is one dated use of it.

**Workouts** (`harrier-workout`)

- A workout is a sport, an optional sub-sport and variant, and a tree of steps and repeat blocks. A step has a length (time, distance, reps or open until the lap button), an intensity class (warm-up, active, recovery, rest, cool-down), an optional target and cadence, a label and notes.
- A target is a zone (by kind, or a range of zones), a percentage of a reference (FTP, CP, CP30, LTHR, max HR, HRR, AeT, threshold pace), an absolute power, heart rate or speed, RPE, or a load for strength. Any target can ramp from its low to its high value.
- Targets resolve on the planned date with the thresholds and zone sets in effect, so a workout follows CP and zone changes.
- **Text format:** close to intervals.icu's. Section lines (`Warmup`, `Main 4x`) open blocks, `-` lines are steps, and indentation nests repeats. Every field the editor can set prints and parses back, so text and the step editor are two views of one model.
- **Library:** built-in workouts per sport are read-only. Duplicating one makes a custom copy that records what it came from. Saving a workout bumps its version.
- **Estimates:** each step's intensity relative to threshold gives the workout's duration, distance, TSS, hrTSS, raw TRIMP and Skiba load, so plans project in any PMC load model.

**Planned workouts**

- A planned workout has a date, an optional time, and either a link to a library workout (with a volume and intensity scale from its plan) or its own steps.
- Editing a planned workout detaches it by default: it keeps its own copy. “Save to workout” writes the change to the library workout instead, and every linked planned workout from today on follows it. “Save as new workout” adds one to the library and links this day to it.
- Workouts are placed by dragging them from the library sidebar onto a calendar day or time, or by writing plan text. Planned workouts move by dragging between days.
- Each completed activity is matched to the planned workout of its sport on its day. The match records compliance (duration, load, time in zones). Planned load against actual calibrates later estimates of that workout, and a planned target met or missed is a bounded observation for the capacity model.

**Plan templates**

- A template is a list of phases (base, build, peak, taper, race, recovery). A phase has a length in weeks, a repeating week pattern (for example 3 load weeks and 1 recovery week at 60 %), weekly slots (weekday, optional time, workout) and a progression: volume and intensity change per load week.
- Built-in templates are read-only. Applying one, or a custom one, creates a plan: its own copy of the template, linked to it, anchored on a start date or ending on an event. Saving a plan as a template adds a new one; only an explicit overwrite replaces the template it came from.
- Plans also read and print as text: phase lines with their pattern and progression, then one line per slot.

**Forecast and checks**

- The PMC projects planned load forward (dashed) in the chosen load model, to show form on an event date.
- Checks flag a CTL ramp above a limit, hard days back to back, high monotony or strain, weeks off the intended intensity split, and weeks beyond availability.
- A planned workout in the past without a matched activity is missed. It can be dropped, moved to the next free day, or the rest of the plan shifted.
- A and B events can carry a taper or mini-taper; the adaptive planner treats planned workouts as fixed days and its suggestions can be accepted into the plan.

**Export**

- FIT workout files for a library or planned workout.
- An iCalendar feed of planned workouts and events, written to a file on every change and optionally served on a local port for calendar subscriptions.

## Maps and segments

The map is just another chart type: it reads the shared hover and selection like the plots do. Segment matching runs in Rust, so it can process the whole history in the background.

**Map**

- MapLibre GL JS draws the route from `get_route`. Rust simplifies the line with Douglas–Peucker (`geo`) and keeps a map from each point back to its stream index.
- The route can be coloured by speed, HR, power or grade using a MapLibre `line-gradient`.
- Hovering a plot moves a marker on the map, hovering the route moves the plot crosshair, and a brush selection highlights that stretch of road.
- **Tiles:** the public OpenStreetMap tile servers are not meant for app traffic. Options are a free tier from a hosted provider such as MapTiler or Stadia, or a self-hosted Protomaps `.pmtiles` file, which also works offline. Put the style URL and key in Settings.

**Creating a segment**

1. Select a stretch on the plot or the map and choose “Create segment”.
2. Rust stores the simplified polyline, a start gate and an end gate (each a point, a radius and a bearing), the length, the elevation gain and the average grade.
3. A background job matches the new segment against every stored activity, reporting progress.

**Matching an activity to a segment**

1. Keep an `rstar` R-tree of activity bounding boxes, and test only activities whose box overlaps the segment's.
2. Walk the track to find where it passes closest to the start gate, within the radius and roughly along the bearing, then the next pass of the end gate.
3. Check that the track between them follows the segment: most of the segment's points (start with 90%) lie within a corridor (start with 25 m), and the distance covered is within 10% of the segment's length. This rejects shortcuts and parallel roads.
4. Interpolate the gate crossing times between samples for sub-second timing.
5. Store the effort with elapsed time, average speed, power and HR, and VAM.

The 25 m, 90% and 10% values are starting points to tune against your own files. New imports are matched against all segments as one of their import jobs.

**Segment views**

- A segment page with its map, profile and a table of efforts, best first.
- A progression chart of time or speed by date, coloured by season, with personal bests marked.
- An overlay of two efforts: power and HR against distance along the segment, so you can see where time was gained.

## macOS packaging and distribution

`tauri build` produces the `.app` and a `.dmg`. Sharing it with other people needs an Apple Developer ID certificate and notarisation, otherwise Gatekeeper blocks the app on first launch.

- **Universal binary:** build with `--target universal-apple-darwin` so one download runs on Apple silicon and Intel Macs.
- **Signing and notarisation:** join the Apple Developer Program, create a Developer ID Application certificate, and give Tauri the signing identity and notarisation credentials (an App Store Connect API key is easiest in CI) through its environment variables.
- **Updates:** `tauri-plugin-updater` with signed update manifests, hosted on GitHub Releases.
- **CI:** a GitHub Actions macOS runner with `tauri-action` to build, sign, notarise and attach the files to a release.
- **Data location:** `~/Library/Application Support/Harrier/` holds the database, original files, pages, custom metrics and plugins.
- **Backups:** “Export library” writes a folder made with SQLite `VACUUM INTO` plus the original files, plugins and chart scripts. Import restores it.
- **Minimum macOS version:** set `minimumSystemVersion` in `tauri.conf.json` once you know which WebKit features you rely on.
- **Licence:** pick one before the first public build. MIT or Apache-2.0 suit a plugin ecosystem. GoldenCheetah is GPL, so porting its code (rather than using the published formulas) would make your app GPL too.

## Build roadmap

Build in five phases, each closed by a gate you can check against your own files. Finish a gate before starting the next phase.

&#91;embedded content: build roadmap · 5 phases, 4 gates\]

The phases are in order, not to scale. Release 1 is the longest, because the parsers and the linked plots carry most of the hard work.

### First steps (phase 0)

- [ ] Create the Cargo workspace with the six `tl-*` crates and `tl-cli`
- [ ] Scaffold Tauri 2 with Vite, TypeScript and Svelte in `app/` and `ui/`
- [ ] Wire up tauri-specta so `bindings.ts` is regenerated on debug builds
- [ ] Write the first migration: `athlete`, `activity`, `stream`, `lap`
- [ ] Copy a few dozen of your own FIT, GPX and TCX files into `fixtures/`
- [ ] FIT parser → `RawActivity` → normaliser → store, with `insta` snapshot tests
- [ ] `import_files` and `list_activities` commands, and a bare activity list in the UI
- [ ] `get_streams` returning raw bytes, and one d3 canvas line plot of heart rate

## Bikes and the bike maintenance link

Design: `docs/adr/0002-bike-maintenance-link.md`, with the protocol in
bike maintenance's ADR 0002. One jj revision per step.

- [x] store: `bike`, `bike_rule`, link tables; `activity.bike_id`,
  `bike_set_at`, `bike_set_by` (migration 039, structural)
- [x] service: bikes with the duplicate guard, dated rules applied as
  bike rides enter the library
- [x] service: bike maintenance link client and syncer (a thread that
  polls each minute and is nudged by changes, rather than a job, so the
  jobs panel is not filled every minute)
- [x] api, ui: Settings → Bikes and → Bike maintenance, bike picker
  in the activity pane and bulk edit, bikes to review, Bike review view,
  `?activity=<id>`

## Data processing and editing

Stored streams stay as read from the file. What charts and metrics see
is built in layers on load, so any setting can change later without
reading files again:

```text
stored (as read) → edits (pinned) → processing (rules) → derived → charts, metrics
```

- **Edits** come first and are the last word: processing never changes
  an edited sample. They are kept per channel as a mask and values beside
  the stored stream, so "revert to imported" and re-reading the file
  keep working.
- **Processing rules** are chosen by sport, sub-sport and stream; the most
  specific rule wins and inherits what it leaves unset from the next one
  down (sport + sub-sport + stream, sport + stream, stream, sport + sub-sport,
  sport, global). A rule sets detection (on, sensitivity), fixing and
  smoothing (method, window). Defaults: detection on, **no fixing, no
  smoothing**; anomalies are flagged for review only.
- **Detectors:** physical limits per sport, rate of change, rolling-median
  spikes (Hampel), stuck values, dropouts, GPS jumps, distance going
  backwards, speed against distance, and optical HR locked onto cadence.
  Pool swims are checked by length (time against nearby lengths of the
  same stroke: about 2× a missed turn, about ½ an extra one).
- **Gaps:** the longest gap the normaliser interpolates across is a
  setting, 25 s by default (GoldenCheetah's smart-recording limit).
- **Preview:** a `processing` option on `streams` requests (stored,
  processed, or trial rules) so any chart shows before and after; the
  settings page previews rules on a chosen activity with the change to
  its totals.
- **Editor:** a "Data" page of the activity: a virtualised grid of the
  1 Hz samples with selection, paste of tab-separated text, a fill handle
  (one value copies, two or more continue a series, ⌥ switches), undo,
  "set constant", "scale range to distance" and distance recomputed from
  edited speed. Edits go into a draft that the page's charts show at once;
  Save commits and recomputes metrics, Cancel discards. "Detect" colours
  flagged cells and lists them to jump to.

One jj revision per step:

- [x] import: pool lengths timed by their own start and elapsed time
  (a Forerunner 945 writes them in batches; reader version 3)
- [x] import, settings: longest interpolated gap as a setting, 25 s
- [x] metrics: detectors and smoothers over streams (pure functions)
- [x] service: processing rules, their resolution, and applying them on
  load, with the metric cache following them
- [x] service, api: anomalies of an activity, and the `processing` option
  on stream requests
- [x] store, service: edit overlay with draft, save and revert
- [x] ui: processing settings with preview
- [x] ui: the data editor's grid, fill handle, paste and undo (a dock
  below the activity's pages, opened by Edit data, rather than a page,
  so every page's charts follow the draft)
- [x] ui: anomalies in the editor
- [x] core, import, store: pool swims keep their lengths (reader
  version 4), as read, saved and drafted
- [x] metrics, service, api: lengths flagged as missed or extra turns,
  and length edits that rebuild speed, distance and stroke rate
- [x] ui: a lengths table in the data editor

## Testing

Most bugs will come from real-world files, so a fixture library of your own files is the most valuable test asset. Start collecting it before writing the parsers.

- **Fixtures:** files from each device and app you use (Garmin, Wahoo, Zwift, Apple Watch via HealthFit, Strava exports, old TCX devices), plus truncated and malformed ones. Store the expected summary next to each.
- **Snapshot tests** with `insta`: each fixture's normalised summary and metric values. A parser change then shows up as a readable diff.
- **Cross-checks against GoldenCheetah:** export GC's metrics for the same activities, and fail the test if NP, TSS or hrTSS differ by more than a small tolerance.
- **Dated values:** an activity on the day a threshold, zone set or weight changes uses the new value, one the day before uses the old one, and an edit recomputes exactly the affected activities.
- **CP fitting:** synthetic efforts generated from a known CP and W′ (with noise) are recovered within tolerance by both models; a season's fit matches GC's CP for the same rides.
- **Body-metric CSV:** files in kg and lb, with and without times, duplicate dates, and blank cells.
- **Property tests** with `proptest`: resampling keeps duration, LTTB keeps the first, last and extreme points, and the PMC is stable over long empty periods.
- **Segment tests** with synthetic tracks: a clean pass, a reversed direction, a shortcut, a partial pass, and a GPS dropout mid-segment.
- **UI unit tests:** Vitest for data shaping and chart config, with `@tauri-apps/api/mocks` standing in for IPC so they run in a normal browser.
- **End-to-end on macOS:** Apple provides no WebDriver for WKWebView. Tauri's [WebdriverIO service](https://v2.tauri.app/develop/tests/webdriver/) gets around this by running an embedded WebDriver server inside a debug build of the app.
- **Performance budgets** (targets to check in CI): bulk import of 1,000 files, opening a 6-hour ride's plots, and a full PMC recompute over 5 years.

## Open decisions

These are cheap to decide now and expensive to change after release 1.

| Decision | Options | Leaning |
| --- | --- | --- |
| UI framework | Svelte 5, Solid, React | Svelte 5: least code around d3-owned DOM |
| Stream storage | zstd blobs in SQLite; Parquet files beside the database | Blobs now. Parquet would let you open data directly in Julia or R, so add an export to it either way |
| Time base | Resample to 1 Hz; keep native rate | 1 Hz, with the original file kept |
| Weight for W/kg | Latest entry on or before the date; 7-day average | Latest entry, with the average as a setting |
| Default CP model | 2-parameter; 3-parameter | 2-parameter by default, 3-parameter one click away |
| Lifting in the combined PMC | Scaled session-RPE; separate lens only | Scaled, with the factor shown in settings |
| Plugin languages | JavaScript only; JavaScript + WebAssembly | JavaScript first; WASM can load inside the same iframe later |
| Map tiles | Hosted provider; self-hosted PMTiles | Hosted for development, PMTiles option for offline use |
| Multi-athlete | Now; later | Schema now, UI later |
| Licence | MIT / Apache-2.0; GPL | Decide before the first public build |
