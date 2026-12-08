import { describe, expect, it } from "vitest";
import { decodeResults, decodeStreams, fromJson } from "../src/api/raw";

/** Builds the binary envelope exactly as crates/harrier-query/src/binary.rs does. */
function encode(results: unknown[], arrays: number[][]): Uint8Array {
  const lengths: number[] = [];
  for (let i = 0; i < arrays.length; i += 2) lengths.push(arrays[i].length);
  const header = new TextEncoder().encode(JSON.stringify({ results, lengths }));
  const start = Math.ceil((4 + header.length) / 4) * 4;
  const floats = arrays.flat();
  const out = new Uint8Array(start + floats.length * 4);
  const dv = new DataView(out.buffer);
  dv.setUint32(0, header.length, true);
  out.set(header, 4);
  floats.forEach((f, i) => dv.setFloat32(start + i * 4, f, true));
  return out;
}

describe("binary result envelope", () => {
  it("decodes stream arrays and passes other results through", () => {
    const bytes = encode(
      [
        { id: "a", result: { kind: "laps", laps: [] } },
        {
          id: "b",
          result: {
            kind: "streams",
            x_axis: "time",
            length: 3,
            series: [
              { channel: "hr", x: [], y: [] },
              { channel: "power", x: [], y: [] },
            ],
          },
        },
      ],
      [[0, 1, 2], [120, NaN, 125], [0], [200]],
    );
    const [laps, streams] = decodeResults(bytes);
    expect(laps.result).toEqual({ kind: "laps", laps: [] });
    if (streams.result.kind !== "streams") throw new Error("expected streams");
    expect(Array.from(streams.result.series[0].x)).toEqual([0, 1, 2]);
    expect(Number.isNaN(streams.result.series[0].y[1])).toBe(true);
    expect(Array.from(streams.result.series[1].y)).toEqual([200]);
  });

  it("turns JSON nulls into NaN gaps", () => {
    const env = fromJson({
      id: "x",
      result: { kind: "streams", x_axis: "time", length: 2, // JSON carries NaN as null even though the type says number.
      series: [{ channel: "hr", x: [0, 1], y: [null as unknown as number, 3] }] },
    });
    if (env.result.kind !== "streams") throw new Error("expected streams");
    expect(Number.isNaN(env.result.series[0].y[0])).toBe(true);
  });
});

describe("get_streams bytes", () => {
  it("decodes named channels with padding", () => {
    const n = 2;
    const parts: number[] = [];
    const bytes: number[] = [];
    const u32 = (v: number) => bytes.push(v & 255, (v >> 8) & 255, (v >> 16) & 255, (v >>> 24) & 255);
    const f32 = (v: number) => {
      const b = new Uint8Array(new Float32Array([v]).buffer);
      bytes.push(...b);
    };
    u32(n);
    u32(2);
    for (const [name, values] of [["hr", [100, 101]], ["power", [200, 201]]] as const) {
      u32(name.length);
      bytes.push(...new TextEncoder().encode(name));
      while (bytes.length % 4 !== 0) bytes.push(0);
      values.forEach(f32);
    }
    void parts;
    const s = decodeStreams(new Uint8Array(bytes));
    expect(s.length).toBe(2);
    expect(Array.from(s.channels.hr!)).toEqual([100, 101]);
    expect(Array.from(s.channels.power!)).toEqual([200, 201]);
  });
});
