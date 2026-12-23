# Harrier

A macOS desktop training log for mixed endurance and strength training,
built with Rust and Tauri: FIT/GPX/TCX/Liftosaur/openGym/GoldenCheetah import,
auto-import from watched folders with a review step, Garmin Connect sync,
merging recordings
of a session, linked activity plots and maps, dated thresholds and zones, PMC, mean-max
and CP fitting, seasons and events, a calendar, body metrics, strength
progression, segments, bikes with dated device and sub-sport rules (kept
in step with [bike maintenance](https://github.com/arnold-c/bikemaintenance)
if you link it), custom Rhai metrics, and user-editable pages with
sandboxed chart plugins.

Install it with `brew install --cask arnold-c/tap/harrier`, or download
the .dmg from the [latest release](https://github.com/arnold-c/Harrier/releases/latest).

To use one library from several computers, run `harrier-server` on an
always-on Mac (`brew install arnold-c/tap/harrier-server`) and connect
each app to it; see
[Running a server](https://harrier.callumarnold.com/server/running-a-server/)
and `docs/adr/0001-optional-library-server.md`.

See the [documentation](https://harrier.callumarnold.com) (source in
`site/`) for how to use it, `plan.md` for the design and `NOTES.md` for
implementation decisions and what still needs doing on a Mac.

## Layout

```text
crates/
  harrier-core      domain types, units, ids, streams, profile rules
  harrier-import    FIT, GPX, TCX, Liftosaur (CSV, JSON), openGym (CSV, backup), body CSV, GoldenCheetah readers; 1 Hz normaliser
  harrier-store     SQLite migrations, repositories, stream codec (zstd f32)
  harrier-metrics   metric registry, built-ins, mean-max, PMC, CP fitting, zones, Rhai
  harrier-geo       route simplification, bounds index, segment matching, offline place names
  harrier-garmin    Garmin Connect Personal API client: key and access tokens, activity list, original files
  harrier-service   library, import pipeline, auto-import review, Garmin sync, merging, jobs, watcher, pages, plugins, backups
  harrier-query     data-request resolver used by every chart; LTTB; binary envelope
  harrier-api       the commands the app answers, by name, and the host they run in
  harrier-server    `harrier-server`: one library and the UI over HTTP, for other computers
  harrier-cli       `harrier` command-line tool
  harrier-fixtures  tests only: paths to the fixture files in test-files/
app/src-tauri       Tauri 2 shell (macOS)
ui/                 Svelte 5 + TypeScript + d3 frontend
schemas/            JSON schemas for pages, plugin manifests and data requests
examples/plugins/   example chart plugins (stream-scatter reads an activity's fields)
site/               documentation site (Astro + Starlight); `just docs-dev`
test-files/         real activity files and exports used as test fixtures (not committed)
```

## Development

```sh
cargo test                 # all crates except the Tauri shell
yarn install && yarn test  # svelte-check, vitest, production build
just icons                 # once: generate app icons (Tauri CLI via yarn)
just dev                   # run the app (macOS)
just dev /tmp/harrier-test # run it on another library folder
just dev-restartable       # run it so restarts work (switching library or server)
just bundle                # universal .app and .dmg (macOS)
just install               # build and install in /Applications (macOS)
just serve /tmp/lib        # serve a library and ui/dist on http://127.0.0.1:3100
just serve-dev /tmp/lib    # the same on port 3101, beside a running server
```

Tests that read fixtures from `test-files/` skip themselves, saying so,
where the folder is missing, as on CI. To run the tests as CI does:
`cargo test --config 'env.HARRIER_TEST_FILES="/nonexistent"'`.

The CLI works on any platform:

```sh
cargo run -p harrier-cli -- --library /tmp/lib import activities/
cargo run -p harrier-cli -- --library /tmp/lib list
cargo run -p harrier-cli -- --library /tmp/lib show 1
cargo run -p harrier-cli -- --library /tmp/lib garmin set-key   # then: garmin sync
```

## Custom charts

Charts are d3 code in a sandbox, and you can write your own in your own
editor:

- **Chart scripts:** in a page's "Add tile", choose "New chart script…".
  Harrier writes a `.js` file to the scripts folder (Settings → Pages &
  charts; `charts/` in the library by default) and opens it in your
  editor. Every save redraws the chart in place, without reloading its
  data. A chart names groups of streams (x, y, z, …) that its settings
  fill from the activity's streams, and gets their values as plain
  arrays. Charts can import shared files from subfolders and packages
  you add through `imports.json`. The folder holds `harrier.d.ts`,
  `harrier-streams.d.ts` and `jsconfig.json`, so your editor's
  JavaScript language server completes stream names, data requests and
  helpers, and `.harrier-errors` lists errors for a quickfix list. See
  `examples/charts` for a heatmap.
- **Plugins:** folders with a manifest, for sharing; see
  `examples/plugins`.

## Licence

GPL-3.0-or-later.

Place names come from [GeoNames](https://www.geonames.org/) (CC BY 4.0),
bundled by the `reverse_geocoder` crate.

The Garmin Connect client (`crates/harrier-garmin`) uses Garmin's
[Personal API](https://developer.garmin.com/gc-developer-program/personal/personal-api),
with a key each user creates for their own account. Garmin's terms allow
it for personal, non-commercial use only.

openGym exercise names (`crates/harrier-import/src/opengym/catalogue.tsv`)
come from [openGym](https://github.com/DuarteSantos8/openGym)'s catalogue
under the AGPL-3.0, with ExerciseDB-derived names under the MIT licence;
see `crates/harrier-import/src/opengym/NOTICE.md`.
