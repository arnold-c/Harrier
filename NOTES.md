# Implementation notes

Decisions made while building from `plan.md`, for review. Each entry says
what was decided and why. Items marked **Review** are the ones most worth a
second look.

## Layout and naming

- The repo root is the Cargo workspace. Crates are named `harrier-*`
  instead of the plan's `tl-*`: `harrier-core`, `harrier-import`,
  `harrier-store`, `harrier-metrics`, `harrier-geo`, `harrier-query`, plus
  `harrier-cli` (binary `harrier`).
- **Added crate `harrier-service`.** The plan has the Tauri crate as a thin
  layer over the domain crates. The import pipeline, calendar assembly and
  similar orchestration need the store, importers and metrics together, and
  both the CLI and the app need them. `harrier-service` holds that
  orchestration so the CLI and the Tauri commands share it, and so it can be
  tested without Tauri.
- `app/src-tauri` is a workspace member but not a default member: it needs
  WebKit and is built on macOS with `cargo tauri dev` / `cargo tauri build`.
  `cargo test` covers every other crate.
- Real activity fixtures live in `activities/` (the user's own files), not
  `fixtures/`. Synthetic fixtures generated in tests stay inside the tests.
- Licence: GPL-3.0-or-later, set in the workspace manifest. **Review:** add
  the full licence text as `LICENSE` (`curl -o LICENSE
  https://www.gnu.org/licenses/gpl-3.0.txt`); the sandbox could not fetch it
  verbatim.

## Housekeeping for the user

- `.pi/sessions/` was tracked by jj before it was added to `.gitignore`.
  Run `jj file untrack .pi/sessions` on the host so session logs stop
  appearing in revisions.
- A stray empty revision (`rsuswlwy`) was created by a concurrent jj
  operation while starting; it can be abandoned.
