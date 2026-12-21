// Decoders for the two raw-byte commands, which carry float arrays without
// JSON: `resolve_requests_raw` (see crates/harrier-query/src/binary.rs) and
// `get_streams` (see crates/harrier-api/src/commands/raw.rs).

import type { StreamChannel as Channel, DataResult, ResultEnvelope, Series } from "./bindings";

/** A streams series with typed arrays; `NaN` in `y` marks a gap. */
export type DecodedSeries = Omit<Series, "x" | "y"> & { x: Float32Array; y: Float32Array };

/** A result with stream arrays decoded to `Float32Array`. */
export type DecodedResult =
  | Exclude<DataResult, { kind: "streams" }>
  | (Omit<Extract<DataResult, { kind: "streams" }>, "series"> & { series: DecodedSeries[] });

export type DecodedEnvelope = { id: string; result: DecodedResult };

type Header = { results: ResultEnvelope[]; lengths: number[] };

function view(buffer: ArrayBuffer | Uint8Array): DataView {
  return buffer instanceof Uint8Array
    ? new DataView(buffer.buffer, buffer.byteOffset, buffer.byteLength)
    : new DataView(buffer);
}

/** Copies `n` little-endian f32s starting at byte `offset`. */
function floats(dv: DataView, offset: number, n: number): Float32Array {
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) out[i] = dv.getFloat32(offset + i * 4, true);
  return out;
}

/** Decodes the binary request-result envelope. */
export function decodeResults(buffer: ArrayBuffer | Uint8Array): DecodedEnvelope[] {
  const dv = view(buffer);
  const headerLength = dv.getUint32(0, true);
  const bytes = new Uint8Array(dv.buffer, dv.byteOffset + 4, headerLength);
  const header = JSON.parse(new TextDecoder().decode(bytes)) as Header;
  let offset = Math.ceil((4 + headerLength) / 4) * 4;
  let next = 0;
  return header.results.map((env) => {
    const r = env.result;
    if (r.kind !== "streams") return { id: env.id, result: r };
    const series = r.series.map((s) => {
      const n = header.lengths[next++];
      const x = floats(dv, offset, n);
      offset += n * 4;
      const y = floats(dv, offset, n);
      offset += n * 4;
      return { channel: s.channel, unit: s.unit, x, y };
    });
    return { id: env.id, result: { ...r, series } };
  });
}

/** Converts a JSON result (nulls for gaps) to the decoded shape. */
export function fromJson(env: ResultEnvelope): DecodedEnvelope {
  const r = env.result;
  if (r.kind !== "streams") return { id: env.id, result: r };
  const arr = (v: (number | null)[]) => Float32Array.from(v, (x) => (x === null ? NaN : x));
  return {
    id: env.id,
    result: { ...r, series: r.series.map((s) => ({ channel: s.channel, unit: s.unit, x: arr(s.x), y: arr(s.y) })) },
  };
}

/** Full-resolution 1 Hz channels. */
export type Streams = { length: number; channels: Partial<Record<Channel, Float32Array>> };

/** Decodes `get_streams`. */
export function decodeStreams(buffer: ArrayBuffer | Uint8Array): Streams {
  const dv = view(buffer);
  const length = dv.getUint32(0, true);
  const count = dv.getUint32(4, true);
  let offset = 8;
  const channels: Streams["channels"] = {};
  const text = new TextDecoder();
  for (let c = 0; c < count; c++) {
    const nameLength = dv.getUint32(offset, true);
    offset += 4;
    const name = text.decode(new Uint8Array(dv.buffer, dv.byteOffset + offset, nameLength)) as Channel;
    offset = Math.ceil((offset + nameLength) / 4) * 4;
    channels[name] = floats(dv, offset, length);
    offset += length * 4;
  }
  return { length, channels };
}
