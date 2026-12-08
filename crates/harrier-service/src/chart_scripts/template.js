// {{title}}: a Harrier chart script. Harrier redraws the chart every time
// this file is saved. harrier.d.ts, next to it, lists what a script can use.

/** @type {import("./harrier").Chart<{ x: string, y: string }>} */
export default {
  name: {{name}},
  // "activity" pages, "overview" pages, or "both".
  scope: "activity",
  // Settings and their defaults; each gets a field in the tile's settings.
  settings: { x: "power", y: "hr" },

  // What to read. Streams are channels ("hr", "power", "speed", ...) or
  // fields from the activity's file ("stance_time", "Form Power", ...);
  // `every` keeps every second, so two streams pair up.
  data: (ctx, s, h) => (ctx.activity ? [h.streams(ctx, [s.x, s.y], { every: true })] : []),

  draw(el, [streams], ctx, s, h) {
    const points = h.pair(streams, s.x, s.y);
    h.scatter(el, points, { x: h.label(s.x), y: h.label(s.y) });
  },
};
