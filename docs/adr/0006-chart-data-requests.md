# Charts get data only through data requests

## Purpose

Records a structural decision already in place: every chart, built-in or
plugin, gets its data by declaring data requests that the host resolves.
No chart calls commands or reads the library itself.

## Decision

- **One read-only request vocabulary** (`harrier_query::DataRequest`,
  documented in `schemas/data-request.schema.json`): streams, metric
  series, activities, PMC, mean-max curves, CP fits, sets, zones, laps,
  routes, segments and so on. It has a schema version.
- **Resolved in one batch.** A page's requests go to the host together
  (`resolve_all`) and come back in one reply.
- **A binary envelope for streams** (`harrier_query::binary`): a JSON
  header, then the stream arrays as raw little-endian `f32`, so long
  series cross IPC or HTTP without JSON encoding.
- **Downsampling on the host** with a gap-aware LTTB
  (`harrier_query::lttb`): each run between gaps gets its share of
  `max_points` and keeps its first, last, minimum and maximum, and gaps
  stay breaks.
- **Plugins use the same path.** A plugin runs in a sandboxed frame and
  only declares requests, checked against the kinds its manifest names
  (`ui/src/plugins/bridge.ts`). Built-in charts go through the same
  resolver, so a plugin can do anything a built-in chart can.

## Consequences

- A new kind of chart data means a new request kind: Rust types, the
  schema, the generated bindings and the plugin bridge's list of kinds.
- Requests cannot change the library, so a plugin cannot either.
- Request options such as which edits and which rules a stream loads
  with (ADR 0004) are open to every chart, including the editor's
  previews.
- Over the server (ADR 0001) the same requests and envelope travel over
  HTTP.

## Considered options

- **Charts calling commands directly**: fewer layers, but plugins would
  need a separate, smaller API, and many charts on a page would mean
  many round trips.
- **JSON for everything**: simpler to read, but much larger and slower
  for streams of tens of thousands of samples.
- **Downsampling in the UI**: whole streams would cross IPC only to be
  thrown away.
