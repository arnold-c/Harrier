<script lang="ts">
  // A workout's profile: each step a bar (or slope, when ramped) as tall as
  // its intensity factor, coloured by what the step is for, on labelled
  // time and intensity axes. Hovering shows a step's length and target.
  // Given `items` and `onchange` it edits too: drag a step's right edge to
  // lengthen or shorten it, its body up or down to change its target (in
  // the target's own kind, through the preview's scale), and right-click
  // to add a zone step after it or remove it. A drag edits the step every
  // repeat of it comes from, and is drawn at once; the edited preview
  // replaces it when it arrives.
  import { onDestroy } from "svelte";
  import type { PreviewStep, Sport, StepTarget, WorkoutItem, WorkoutStep } from "../../api/bindings";
  import { duration } from "../../lib/format";
  import { INTENSITY_COLOURS, INTENSITY_LABELS, insertAfter, itemAt, lengthText, removeAt, resolvedText, stepItem } from "../../lib/workouts";
  import {
    applyEdit,
    clockLabel,
    durationForLength,
    editedSteps,
    intensityTicks,
    lengthForDuration,
    meanIf,
    pathKey,
    resizable,
    targetForIntensity,
    targetText,
    timeTicks,
    zonePresets,
    type StepEdit,
  } from "../../lib/workout-drag";

  let {
    steps,
    sport,
    items = null,
    pool = null,
    readonly = false,
    onchange,
  }: {
    steps: PreviewStep[];
    sport: Sport;
    /** The workout's items, to edit on the chart; without them it only shows. */
    items?: WorkoutItem[] | null;
    /** Pool length for swims, m, which dragged distances snap to. */
    pool?: number | null;
    readonly?: boolean;
    onchange?: (items: WorkoutItem[]) => void;
  } = $props();

  const HEIGHT = 180;
  /** Unique per chart, as an editor and a plan's detail can both show one. */
  const clipId = `workout-plot-${Math.random().toString(36).slice(2)}`;
  const M = { left: 44, right: 10, top: 8, bottom: 34 };
  /** Pixels either side of a step's right edge that grab its length. */
  const EDGE = 6;

  type Drag = {
    mode: "length" | "intensity";
    index: number;
    step: WorkoutStep;
    startX: number;
    startY: number;
    /** The scales at the start, kept so the axes hold still under the pointer. */
    total: number;
    top: number;
    edit: StepEdit;
    moved: boolean;
  };

  let width = $state(600);
  let drag = $state<Drag | null>(null);
  /** A finished drag, drawn until the preview of the edited workout arrives. */
  let pending = $state<StepEdit | null>(null);
  let hover = $state<{ index: number; x: number; y: number } | null>(null);
  let menu = $state<{ index: number | null; x: number; y: number } | null>(null);
  let svg = $state<SVGSVGElement | null>(null);

  $effect(() => {
    void steps;
    pending = null;
  });

  const editable = $derived(!readonly && items != null && onchange != null);
  const edit = $derived(drag?.edit ?? pending);
  const shown = $derived(editedSteps(steps, edit));
  const total = $derived(drag?.total ?? Math.max(1, shown.reduce((s, p) => s + p.duration_s, 0)));
  const top = $derived(drag?.top ?? Math.max(1.2, ...shown.map((s) => Math.max(s.if_start, s.if_end))) * 1.05);
  const plotW = $derived(Math.max(1, width - M.left - M.right));
  const plotH = HEIGHT - M.top - M.bottom;
  const x = (t: number) => M.left + (t / total) * plotW;
  const y = (v: number) => M.top + plotH - (Math.max(0, v) / top) * plotH;
  const xTicks = $derived(timeTicks(total, Math.max(2, Math.floor(plotW / 70))));
  const yTicks = $derived(intensityTicks(top));

  /** The source step of a drawn step, when the chart has the items. */
  function sourceOf(s: PreviewStep): WorkoutStep | null {
    const item = items ? itemAt(items, s.path) : undefined;
    return item?.type === "step" ? item : null;
  }

  /** The pointer in the chart's own pixels. */
  function local(e: MouseEvent): { px: number; py: number } {
    const r = svg!.getBoundingClientRect();
    return { px: e.clientX - r.left, py: e.clientY - r.top };
  }

  function stepAt(px: number): number | null {
    const t = ((px - M.left) / plotW) * total;
    const i = shown.findIndex((s) => t >= s.start_s && t < s.start_s + s.duration_s);
    return i < 0 ? null : i;
  }

  /** What pressing at `px` over step `i` drags: its length near its right edge, else its target. */
  function modeAt(i: number, px: number): Drag["mode"] | null {
    const s = shown[i];
    const src = sourceOf(s);
    if (!editable || !src) return null;
    if (Math.abs(px - x(s.start_s + s.duration_s)) <= EDGE && resizable(src.length)) return "length";
    return src.target && s.scale ? "intensity" : null;
  }

  /** The step whose right edge is near `px`, before the one under it. */
  function grabbed(px: number): { index: number; mode: Drag["mode"] } | null {
    for (const [i, s] of shown.entries()) {
      if (Math.abs(px - x(s.start_s + s.duration_s)) <= EDGE && modeAt(i, px) === "length") return { index: i, mode: "length" };
    }
    const i = stepAt(px);
    const mode = i == null ? null : modeAt(i, px);
    return i == null || !mode ? null : { index: i, mode };
  }

  const cursor = $derived.by(() => {
    if (drag) return drag.mode === "length" ? "ew-resize" : "ns-resize";
    if (!hover || !editable) return "default";
    const g = grabbed(hover.x);
    return g?.mode === "length" ? "ew-resize" : g?.mode === "intensity" ? "ns-resize" : "default";
  });

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    menu = null;
    const { px, py } = local(e);
    const g = grabbed(px);
    if (!g) return;
    const s = shown[g.index];
    const step = sourceOf(s)!;
    svg!.setPointerCapture(e.pointerId);
    drag = { mode: g.mode, index: g.index, step, startX: px, startY: py, total, top, edit: { path: s.path }, moved: false };
    e.preventDefault();
  }

  function onpointermove(e: PointerEvent) {
    const { px, py } = local(e);
    if (!drag) {
      const i = stepAt(px);
      hover = i == null || py < M.top || py > M.top + plotH ? null : { index: i, x: px, y: py };
      return;
    }
    hover = { index: drag.index, x: px, y: py };
    const s = steps[drag.index];
    const moved = drag.moved || Math.abs(px - drag.startX) > 2 || Math.abs(py - drag.startY) > 2;
    if (!moved) return;
    if (drag.mode === "length") {
      const toS = Math.max(5, s.duration_s + ((px - drag.startX) / plotW) * drag.total);
      const length = lengthForDuration(drag.step.length, s.duration_s, toS, sport, pool);
      if (!length) return;
      drag = { ...drag, moved, edit: { path: s.path, length, durationS: durationForLength(drag.step.length, length, s.duration_s) } };
    } else {
      const from = 0.5 * (s.if_start + s.if_end);
      const want = from - ((py - drag.startY) / plotH) * drag.top;
      const target = targetForIntensity(drag.step.target!, s.scale!, want, sport);
      const to = meanIf(target, s.scale!) ?? want;
      drag = { ...drag, moved, edit: { path: s.path, target, ifShift: to - from } };
    }
  }

  function onpointerup() {
    if (!drag) return;
    const { edit: done, moved } = drag;
    drag = null;
    if (!moved || (!done.length && !done.target) || !items || !onchange) return;
    pending = done;
    onchange(applyEdit(items, done));
  }

  function cancelDrag() {
    drag = null;
  }

  function oncontextmenu(e: MouseEvent) {
    if (!editable) return;
    e.preventDefault();
    const { px, py } = local(e);
    menu = { index: stepAt(px), x: px, y: py };
  }

  function addStep(step: WorkoutStep) {
    if (!items || !onchange || !menu) return;
    const item = stepItem(step);
    onchange(menu.index == null ? [...items, item] : insertAfter(items, shown[menu.index].path, item));
    menu = null;
  }

  function removeStep() {
    if (!items || !onchange || menu?.index == null) return;
    onchange(removeAt(items, shown[menu.index].path));
    menu = null;
  }

  // Escape cancels a drag or closes the menu before the editor sees it,
  // and a press outside the menu closes it.
  function onkeydown(e: KeyboardEvent) {
    if (e.key !== "Escape" || (!drag && !menu)) return;
    e.preventDefault();
    e.stopPropagation();
    cancelDrag();
    menu = null;
  }
  function onwindowpointerdown(e: PointerEvent) {
    if (menu && !(e.target as Element).closest?.(".chart-menu")) menu = null;
  }
  $effect(() => {
    window.addEventListener("keydown", onkeydown, true);
    window.addEventListener("pointerdown", onwindowpointerdown, true);
    return () => {
      window.removeEventListener("keydown", onkeydown, true);
      window.removeEventListener("pointerdown", onwindowpointerdown, true);
    };
  });
  onDestroy(cancelDrag);

  /** The tooltip's lines for drawn step `i`: what it is, how long, its target and intensity. */
  function tooltip(i: number): string[] {
    const s = shown[i];
    const src = sourceOf(s);
    const mine = edit && pathKey(edit.path) === pathKey(s.path) ? edit : null;
    const repeats = shown.filter((p) => pathKey(p.path) === pathKey(s.path)).length;
    const length = mine?.length ?? src?.length;
    const target: StepTarget | null | undefined = mine?.target ?? src?.target;
    const lines = [
      `${s.label || INTENSITY_LABELS[s.intensity]}${repeats > 1 ? ` · ×${repeats}` : ""}`,
      `${duration(s.duration_s)}${length?.kind === "distance" ? ` · ${lengthText(length)}` : ""}`,
    ];
    if (mine?.target) lines.push(targetText(mine.target, sport));
    else if (target && s.target) {
      const relative = target.kind.type === "zone" || target.kind.type === "percent";
      lines.push(relative ? `${targetText(target, sport)} · ${resolvedText(s.target, sport)}` : resolvedText(s.target, sport));
    } else if (s.target) lines.push(resolvedText(s.target, sport));
    else if (target) lines.push(targetText(target, sport));
    const a = Math.round(s.if_start * 100);
    const b = Math.round(s.if_end * 100);
    lines.push(`${a === b ? a : `${a} → ${b}`}% of threshold`);
    if (editable && src && !drag) {
      const hints = [resizable(src.length) ? "drag the right edge for length" : "", src.target && s.scale ? "drag up or down for intensity" : ""].filter(Boolean);
      if (hints.length) lines.push(hints.join("; "));
    }
    return lines;
  }

  const presets = $derived(zonePresets(sport));
</script>

<div class="wrap" bind:clientWidth={width}>
  <!-- The step editor and the text edit the same steps from the keyboard. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <svg
    bind:this={svg}
    width={width}
    height={HEIGHT}
    class="chart"
    style:cursor
    role="img"
    aria-label="Workout profile"
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={cancelDrag}
    onpointerleave={() => !drag && (hover = null)}
    {oncontextmenu}
  >
    <rect class="plot" x={M.left} y={M.top} width={plotW} height={plotH} />
    <clipPath id={clipId}><rect x={M.left} y={M.top} width={plotW} height={plotH} /></clipPath>

    {#each yTicks as v (v)}
      <line class="grid" class:threshold={v === 1} x1={M.left} x2={M.left + plotW} y1={y(v)} y2={y(v)} />
      <text class="tick" x={M.left - 4} y={y(v)} text-anchor="end" dominant-baseline="middle">{Math.round(v * 100)}%</text>
    {/each}
    {#each xTicks as t (t)}
      <line class="axis" x1={x(t)} x2={x(t)} y1={M.top + plotH} y2={M.top + plotH + 4} />
      <text class="tick" x={x(t)} y={M.top + plotH + 14} text-anchor={t === 0 ? "start" : "middle"}>{clockLabel(t)}</text>
    {/each}
    <text class="title" x={M.left + plotW / 2} y={HEIGHT - 3} text-anchor="middle">Time (h:mm)</text>
    <text class="title" transform={`translate(10 ${M.top + plotH / 2}) rotate(-90)`} text-anchor="middle">Intensity (% of threshold)</text>

    <g clip-path={`url(#${clipId})`}>
      {#each shown as s, i (i)}
        <polygon
          class="step"
          class:active={hover?.index === i || drag?.index === i}
          points={`${x(s.start_s)},${y(0)} ${x(s.start_s)},${y(s.if_start)} ${x(s.start_s + s.duration_s)},${y(s.if_end)} ${x(s.start_s + s.duration_s)},${y(0)}`}
          fill={INTENSITY_COLOURS[s.intensity]}
        />
      {/each}
    </g>
    <line class="axis" x1={M.left} x2={M.left + plotW} y1={M.top + plotH} y2={M.top + plotH} />
    <line class="axis" x1={M.left} x2={M.left} y1={M.top} y2={M.top + plotH} />
  </svg>

  {#if hover && !menu && shown[hover.index]}
    <div class="tip" class:left={hover.x > width - 200} style:left="{hover.x}px" style:top="{Math.max(0, hover.y - 10)}px">
      {#each tooltip(hover.index) as line, i (i)}<div class:muted={i > 1}>{line}</div>{/each}
    </div>
  {/if}

  {#if menu}
    <div class="chart-menu" class:left={menu.x > width - 180} style:left="{menu.x}px" style:top="{menu.y}px">
      {#if presets.length}
        <div class="muted head">Add a step {menu.index == null ? "at the end" : "after this one"}</div>
        {#each presets as p (p.label)}
          <button onclick={() => addStep(p.step)}>{p.label}</button>
        {/each}
      {/if}
      {#if menu.index != null}
        <button class="danger" onclick={removeStep}>Remove this step</button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    width: 100%;
  }
  .chart {
    display: block;
    user-select: none;
    touch-action: none;
  }
  .plot {
    fill: var(--panel-2);
  }
  .grid {
    stroke: var(--border);
    stroke-width: 1;
  }
  .grid.threshold {
    stroke: var(--muted);
    stroke-dasharray: 3 3;
  }
  .axis {
    stroke: var(--muted);
    stroke-width: 1;
  }
  .tick,
  .title {
    fill: var(--muted);
    font-size: calc(10px * var(--font-scale, 1));
  }
  .step {
    opacity: 0.85;
    stroke: var(--panel);
    stroke-width: 0.5;
  }
  .step.active {
    opacity: 1;
    stroke: var(--fg, currentColor);
    stroke-width: 1;
  }
  .tip,
  .chart-menu {
    position: absolute;
    z-index: 5;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.25);
    font-size: calc(11px * var(--font-scale, 1));
  }
  .tip {
    transform: translate(12px, -100%);
    padding: 4px 8px;
    pointer-events: none;
    white-space: nowrap;
  }
  .tip.left {
    transform: translate(calc(-100% - 12px), -100%);
  }
  .chart-menu {
    display: flex;
    flex-direction: column;
    padding: 4px;
    min-width: 160px;
  }
  .chart-menu.left {
    transform: translateX(-100%);
  }
  .chart-menu .head {
    padding: 2px 6px 4px;
  }
  .chart-menu button {
    border: none;
    background: none;
    text-align: left;
    padding: 3px 6px;
  }
  .chart-menu button:hover {
    background: var(--panel-2);
  }
  .muted {
    color: var(--muted);
  }
</style>
