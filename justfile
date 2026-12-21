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

# Under `tauri dev` a restart (connecting to a server, changing the
# library folder) stops the dev server and leaves a blank window; this
# keeps Vite running until Ctrl-C. Without a library it opens the saved
# library or server, as the installed app does (they share location.json).
# Connected to a server, it shows the server's UI (ui/dist), not Vite's.
# Run the app with restarts that work, e.g. to connect to `just serve`.
dev-restartable library="":
    #!/usr/bin/env bash
    set -euo pipefail
    yarn dev &
    vite=$!
    trap 'kill $vite 2>/dev/null' EXIT
    HARRIER_LIBRARY="{{library}}" cargo run -p harrier-app
    # The app may have restarted as a new process: keep Vite for it.
    wait $vite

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

# Builds the UI into ui/dist and serves it; open http://127.0.0.1:<port>
# here. After UI changes, `yarn build` and reload: the server reads
# ui/dist on every request. Without a library, it serves the app's
# (~/Library/Application Support/Harrier): quit the app first.
# Serve a library to other computers, e.g. `just serve /tmp/lib https://mini.tailnet.ts.net`.
serve library="" origin="" port="3100":
    yarn build
    cargo run -p harrier-server -- --ui ui/dist --listen 127.0.0.1:{{port}} \
        {{ if library != "" { "--library " + quote(library) } else { "" } }} \
        {{ if origin != "" { "--origin " + quote(origin) } else { "" } }}

# `just serve` on port 3101, beside a harrier-server on 3100 (such as
# `brew services`). Give it a copy of the library: the other server
# holds the lock on its own, e.g. `just serve-dev ~/harrier-dev-lib`.
serve-dev library="" origin="": (serve library origin "3101")

# Build harrier-server with the UI built in, into target/release.
server-build:
    yarn build
    cargo build --release -p harrier-server --features embed-ui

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

# Install the docs site's dependencies (site/ is its own yarn project).
docs-install:
    cd site && yarn install

# Run the docs site locally at http://localhost:4321/.
docs-dev:
    cd site && yarn dev

# Build the docs site into site/dist/.
docs-build:
    cd site && yarn build

# Build the docs site and deploy it to Cloudflare Workers (site/wrangler.jsonc).
docs-deploy: docs-build
    cd site && npx wrangler@latest deploy

# Turn a screen recording into a docs video and poster (needs ffmpeg),
# e.g. `just docs-video merge-stack ~/Desktop/recording.mov`.
docs-video name input:
    ffmpeg -y -i "{{input}}" -vf "scale='min(1600,iw)':-2,fps=30" -c:v libx264 -crf 26 -preset slow -pix_fmt yuv420p -an -movflags +faststart "site/public/videos/{{name}}.mp4"
    ffmpeg -y -ss 1 -i "site/public/videos/{{name}}.mp4" -frames:v 1 -q:v 3 "site/public/videos/{{name}}.jpg"

# Performance budgets (slow).
perf:
    cargo test --release -p harrier-query --test perf -- --ignored --nocapture
