# Harrier docs

The documentation site, built with [Astro](https://astro.build) and
[Starlight](https://starlight.astro.build), and served from a Cloudflare
Worker at <https://harrier.callumarnold.com> (`wrangler.jsonc`: static
assets only, no Worker code).

It is a yarn project of its own (note its own `yarn.lock`), so the app's
dependencies stay as they are.

```sh
just docs-install   # once
just docs-dev       # http://localhost:4321/
just docs-build     # static site in site/dist/
just docs-deploy    # build, then `wrangler deploy` (signs in on first use)
```

## Deploying

Either run `just docs-deploy` from your Mac, or connect the repository in
the Cloudflare dashboard (Workers & Pages → Create → Import a repository)
so every push to `main` deploys, with preview URLs for other branches:

| Setting | Value |
| --- | --- |
| Root directory | `site` |
| Build command | `yarn build` |
| Deploy command | `npx wrangler deploy` |

The Worker's name in the dashboard must match `name` in `wrangler.jsonc`
(`harrier-docs`).

Pages are MDX files in `src/content/docs/`; the sidebar is set in
`astro.config.mjs`.

## Videos

Each `<Video name="…" />` on a page shows `public/videos/<name>.mp4` (and
`<name>.webm` and a `<name>.jpg` poster, when there) or, until the file
exists, a placeholder listing the shots to record. `VIDEOS.md` lists them
all.

To add one, record the window (⇧⌘5 → *Record Selected Portion*), then
convert it, which also makes a poster:

```sh
just docs-video merge-stack ~/Desktop/Screen\ Recording.mov
```

That needs `ffmpeg` (`brew install ffmpeg`). Keep recordings short (10–30
s), at a window size around 1600 × 1000, with no sound.
