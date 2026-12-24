# Every stream is 1 Hz, with gaps kept as gaps

## Purpose

Records a structural decision already in place: whatever a file's
sampling, its streams are resampled to one sample a second on reading,
and stretches with no data stay gaps.

## Decision

- **1 Hz everywhere.** The normaliser (`harrier_import::normalise`)
  interpolates every channel and field onto whole seconds from the start.
  Sample `i` is second `i`, so time is implicit and every stream of an
  activity has the same length (`harrier_core::Streams`).
- **Gaps up to 25 s are filled; longer ones stay gaps.** 25 s is
  GoldenCheetah's limit for Garmin's smart recording (Harrier used 15 s
  before). A longer gap (a pause or a dropout) is `NaN` and not moving,
  never zero, so charts draw a break and averages skip it. The limit is
  a setting (1–300 s), used for files read from then on.
- **Pool swims are built from their lengths**, each at its own steady
  speed, as GoldenCheetah builds them. A length runs from its
  `start_time` for its elapsed time, not to its `timestamp`, as a
  Forerunner 945 stamps lengths in batches. `tests/pool_swim.rs` checks
  a swim against GoldenCheetah's import of the same file. Unlike
  GoldenCheetah, Harrier keeps the clock and the watch's laps rather
  than laying lengths end to end with a lap at every rest.

## Consequences

- Metrics, detectors, charts, merges and custom Rhai metrics can index
  by second and line streams up without timestamps. Windows (NP's 30 s,
  mean-max durations) are counts of samples.
- Data recorded faster than 1 Hz (such as 4 Hz power) loses detail. Data
  recorded slower (smart recording) is interpolated within the limit.
- Changing the gap limit leaves stored activities as they are until
  their files are re-read.
- `stream.sample_hz` exists in the schema but is always 1.

## Considered options

- **Keep each file's own sample times**: no loss, but every consumer
  would need timestamps and alignment, and recordings of one session
  could not be stacked sample by sample.
- **Fill every gap**: smooth lines, but a paused ride would show minutes
  of made-up power and heart rate.
- **Zeros for gaps**: simple, but averages and charts would treat a
  pause as effort at zero.
