# Development tasks. Run `just --list` to see them.

# Rust tests for every crate except the Tauri shell.
test:
    cargo test

# Frontend checks: svelte-check, vitest and a production build.
test-ui:
    yarn test

# Everything that runs without macOS.
check: test test-ui

# Regenerate ui/src/api/bindings.ts from the Tauri commands (macOS).
bindings:
    cargo test -p harrier-app export_bindings

# Generate the app icons from the SVG source (macOS, needs the Tauri CLI).
icons:
    cd app/src-tauri && cargo tauri icon icons/icon.svg

# Run the desktop app in development (macOS).
dev:
    cd app/src-tauri && cargo tauri dev

# Build a universal macOS app and DMG.
bundle:
    cd app/src-tauri && cargo tauri build --target universal-apple-darwin

# Import a folder into a library with the CLI, e.g. `just seed ./activities /tmp/lib`.
seed folder library:
    cargo run -p harrier-cli -- --library {{library}} import {{folder}}

# Performance budgets (slow).
perf:
    cargo test --release -p harrier-query --test perf -- --ignored --nocapture
