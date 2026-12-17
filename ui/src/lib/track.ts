// A GPS track drawn in a small box, for previews without a map.

/**
 * The `[lat, lon]` points as `[x, y]` filling `width` × `height` less `pad`
 * on every side, centred and north up, keeping the track's shape (longitude
 * is scaled by the cosine of the middle latitude).
 */
export function projectTrack(points: [number, number][], width: number, height: number, pad = 2): [number, number][] {
  if (points.length === 0) return [];
  const lats = points.map((p) => p[0]);
  const lons = points.map((p) => p[1]);
  const [minLat, maxLat] = [Math.min(...lats), Math.max(...lats)];
  const [minLon, maxLon] = [Math.min(...lons), Math.max(...lons)];
  const kx = Math.cos((((minLat + maxLat) / 2) * Math.PI) / 180);
  const spanX = (maxLon - minLon) * kx;
  const spanY = maxLat - minLat;
  const scale = Math.min((width - 2 * pad) / (spanX || 1), (height - 2 * pad) / (spanY || 1));
  const ox = (width - spanX * scale) / 2;
  const oy = (height - spanY * scale) / 2;
  return points.map(([lat, lon]) => [ox + (lon - minLon) * kx * scale, oy + (maxLat - lat) * scale]);
}

/** Projected points as an SVG path; empty without two points. */
export function svgPath(xy: [number, number][]): string {
  if (xy.length < 2) return "";
  return xy.map(([x, y], i) => `${i === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`).join("");
}
