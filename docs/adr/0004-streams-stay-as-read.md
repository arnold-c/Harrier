# Streams stay as read; everything else is layered on load

## Purpose

Records a structural decision already in place: an activity's stored
streams are never changed after reading. Hand edits, processing rules
and derived channels are applied each time streams load, so any setting
can change later and any edit can be taken back.

## Decision

- **Stored streams are what the reader made of the file**: 1 Hz
  channels and fields (ADR 0005), in `stream` rows. Only re-reading the
  original file replaces them.
- **Streams load in layers** (`Library::streams_by_key_as`):
  1. the streams as stored;
  2. hand edits: the saved edits, or the editor's draft when it is open
     (`EditsView`);
  3. the processing rules (`harrier_metrics::processing`), which never
     change an edited sample (`Pinned`);
  4. derived channels (`gap_speed`, `np_power`, `xpower`;
     `harrier_metrics::derived`), worked out from the result.
- **Edits are an overlay**: per stream, a mask of edited samples and
  their values (`harrier_store::edits::Overlay`), saved or as a draft.
  The draft is complete in itself, so Save and Discard are one step
  each. Saving updates the activity's distance when distance was edited.
- **Anomalies are flagged, not fixed**, by default, and nothing is
  smoothed unless a rule asks. Filling and smoothing are rules, so they
  sit in layer 3 like any other.
- **Data requests choose their layers.** A `streams` request can ask for
  the draft or no edits, and for the rules as set, none, or rules to
  preview (`StreamProcessing::Trial`). The editor's page and the
  processing settings preview through the same path as every chart.
- **Merges and stacking read streams with saved edits but without
  rules**, so the merged activity stores no processed values and its own
  rules apply on load.

## Consequences

- Loading costs a little every time: overlays are applied and rules run
  on each load. Metric caches are keyed by a signature of the metric
  registry and of non-default rules, so changing a rule recomputes every
  activity's metrics (see **For review** in `NOTES.md`).
- Readers can improve without losing work. `READER_VERSION` marks what
  the readers capture; older activities are re-read at start-up, adding
  only what is missing, and their edits stay on top. When a reader was
  wrong rather than incomplete (pool swims before version 3), or when
  the user asks, an activity is read again replacing its streams, and
  its edits outlast that too.
- An overlay is per second, so after a replacing re-read that moves an
  activity's samples, its edits stay at the same seconds.
- The editor and the rules never fight over a sample: an edit wins.

## Considered options

- **Store processed streams**: cheaper loads, but changing a rule would
  need every file re-read, and a fix could never be undone.
- **Edit the stored streams in place**: simplest to read, but an edit
  could not be taken back, and re-reading a file would lose it.
- **Keep each edit as a new version of the stream**: full history, but
  more storage and more machinery than one overlay and one draft need.
