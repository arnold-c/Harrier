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

# The Tauri CLI comes from the root package.json (`yarn install`), so no
# global `cargo install tauri-cli` is needed.

# Generate the app icons from the SVG source.
icons:
    yarn tauri icon app/src-tauri/icons/icon.svg --output app/src-tauri/icons

# Run the desktop app in development (macOS). Optionally point it at a
# library folder for this run, e.g. `just dev /tmp/harrier-test`.
dev library="":
    HARRIER_LIBRARY="{{library}}" yarn tauri dev

# Build a universal macOS app and DMG.
bundle:
    yarn tauri build --target universal-apple-darwin

# Build the app for this Mac and install it, replacing any older copy
# (macOS), e.g. `just install` or `just install ~/Applications`.
install dest="/Applications":
    yarn install
    yarn tauri build --bundles app
    mkdir -p "{{dest}}"
    rm -rf "{{dest}}/Harrier.app"
    cp -R target/release/bundle/macos/Harrier.app "{{dest}}/"

# Import a folder into a library with the CLI, e.g. `just seed ./activities /tmp/lib`.
seed folder library:
    cargo run -p harrier-cli -- --library {{library}} import {{folder}}

# Regenerate openGym's exercise names for its backup import
# (crates/harrier-import/src/opengym/catalogue.tsv) from openGym's GitHub
# catalogue. Fetches only catalogue/, never its media.
opengym-catalogue:
    rm -rf target/opengym
    git clone --quiet --depth 1 --filter=blob:none --sparse https://github.com/DuarteSantos8/openGym.git target/opengym
    git -C target/opengym sparse-checkout set catalogue/exercises
    cargo run --quiet -p harrier-import --example opengym_catalogue -- target/opengym/catalogue/exercises crates/harrier-import/src/opengym/catalogue.tsv "commit $(git -C target/opengym rev-parse --short HEAD)"

# Performance budgets (slow).
perf:
    cargo test --release -p harrier-query --test perf -- --ignored --nocapture
