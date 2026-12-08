# Harrier

A macOS desktop training log for mixed endurance and strength training,
built with Rust and Tauri. See `plan.md` for the design and `NOTES.md` for
implementation decisions.

## Layout

```text
crates/
  harrier-core      domain types, units, ids, streams, errors
  harrier-import    FIT, GPX, TCX, Liftosaur, CSV and GoldenCheetah readers
  harrier-store     SQLite migrations, repositories, stream codec
  harrier-metrics   metric registry, built-ins, mean-max, PMC, CP, Rhai
  harrier-geo       simplification, bounds, segment matching
  harrier-query     data-request resolver used by every chart
  harrier-service   orchestration shared by the CLI and the app
  harrier-cli       `harrier` command-line tool
app/src-tauri       Tauri 2 shell (macOS)
ui/                 Svelte 5 + TypeScript + d3 frontend
schemas/            JSON schemas for pages, plugins and data requests
activities/         real activity files used as test fixtures
```

## Development

```sh
cargo test                 # all domain crates
cd ui && yarn install && yarn test
cargo tauri dev            # on macOS, from app/src-tauri
```
