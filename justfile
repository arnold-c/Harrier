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

# Build a universal macOS app and DMG, with the signed update bundle
# (Harrier.app.tar.gz and .sig) the app's updater downloads. Needs the
# updater's private key in TAURI_SIGNING_PRIVATE_KEY (and its password
# in TAURI_SIGNING_PRIVATE_KEY_PASSWORD), as the release workflow sets.
bundle:
    yarn tauri build --target universal-apple-darwin

# Build the app for this Mac and install it, replacing any older copy
# (macOS), e.g. `just install` or `just install ~/Applications`. No
# update bundle, so the updater's private key is not needed.
install dest="/Applications":
    yarn install
    yarn tauri build --bundles app --config '{"bundle": {"createUpdaterArtifacts": false}}'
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

# Set the version everywhere it is kept, e.g. `just release 0.4.2`: the
# app (tauri.conf.json, which the release workflow checks the tag
# against), the Rust workspace (harrier-server --version, which the
# Homebrew formula's test checks) with Cargo.lock, and the UI package,
# in a revision of its own described `release: version <version>` and
# tagged v<version>, with a new empty revision on top. Then push the
# revision and the tag: the tag starts the release workflow.
release version:
    #!/usr/bin/env bash
    set -euo pipefail
    export VERSION="{{version}}"
    if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
        echo "Not a version like 0.4.2 or 0.5.0-beta.1: $VERSION" >&2
        exit 1
    fi
    if git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null; then
        echo "Tag v$VERSION already exists." >&2
        exit 1
    fi
    # The bump gets its own revision unless @ is empty and undescribed.
    if [ "$(jj log -r @ --no-graph -T 'if(empty && !description, "fresh")')" != "fresh" ]; then
        jj new
    fi
    # Each file's first matching line only; dies when there is none.
    bump() {
        perl -0pi -e "s/$2/\${1}\"\$ENV{VERSION}\"/m or die \"no version in $1\n\"" "$1"
    }
    bump app/src-tauri/tauri.conf.json '^(\s*"version":\s*)"[^"]*"'
    bump ui/package.json '^(\s*"version":\s*)"[^"]*"'
    bump Cargo.toml '^(version\s*=\s*)"[^"]*"'
    cargo update --workspace --offline --quiet
    echo "Version $VERSION in:"
    rg -n --no-heading '^\s*"version"|^version' app/src-tauri/tauri.conf.json ui/package.json Cargo.toml
    jj describe -m "release: version $VERSION"
    # Leave the release revision, so later edits don't rewrite it under
    # its tag; jj exports the tag to git as a lightweight tag.
    jj new
    jj tag set "v$VERSION" -r @-
    echo "Tagged v$VERSION. To publish, push the release, then the tag:"
    echo "  jj bookmark set main -r @- && jj git push --bookmark main"
    echo "  git push origin v$VERSION"

# Release notes as the release workflow writes them: revision titles
# since the last tag, grouped by scope. `just changelog` shows what is
# not released yet; `just changelog v0.4.1` a past release's.
changelog tag="HEAD":
    bash scripts/changelog.sh {{quote(tag)}}

# Performance budgets (slow).
perf:
    cargo test --release -p harrier-query --test perf -- --ignored --nocapture
