<script lang="ts">
  // Edits an activity's samples in a grid, one row a second, below its
  // pages: every chart there loads the editor's draft (layout/context.ts),
  // so it follows each edit. Select cells by clicking and dragging (Shift
  // extends) or with the arrow keys (Shift extends, ⌘ jumps to an edge;
  // Tab, Home, End, Page Up and Down too); double-click a cell (or press Enter or F2) to type a value,
  // which Enter keeps (moving down), Tab keeps (moving right), ⌘Enter
  // puts in every selected cell and Escape drops; clicking elsewhere
  // keeps it. Delete makes a gap, copy and paste
  // tab-separated cells, and drag the fill handle at the selection's
  // bottom-right corner to fill the rows below as a spreadsheet does (one
  // value copies, several continue their trend; hold ⌥ to repeat them).
  // "Find anomalies" colours the cells the detectors flag and lists them.
  // Nothing reaches the library's charts and metrics until Save.
  import { onMount } from "svelte";
  import { api, errorMessage, resolve } from "../../api/client";
  import type { Activity, Anomaly, DataRequest, EditOp, EditSummary, EditsView, PoolSwimView, StreamKey } from "../../api/client";
  import LengthsPanel from "./LengthsPanel.svelte";
  import type { DecodedResult } from "../../api/raw";
  import { askConfirm, askText, notify } from "../../lib/ask";
  import { duration } from "../../lib/format";
  import { isTextEntry } from "../../lib/keys";
  import { speedShow } from "../../lib/pace";
  import { unitsFor } from "../../lib/units";
  import {
    ANOMALY_LABELS,
    cellAfterKey,
    EDITABLE,
    applyWrite,
    columnFor,
    dense,
    fillValues,
    flagsByCell,
    fromTsv,
    ordered,
    revertEdits,
    scaledToDistance,
    toTsv,
    writeEdits,
  } from "../../lib/data-edit";
  import type { CellRange, Column, GridStream } from "../../lib/data-edit";
  import { draftActivity, draftVersion, selection, unitPrefs, xAxis } from "../../state/context";

  let { activity, channels, onclose }: { activity: Activity; channels: string[]; onclose: () => void } = $props();

  const ROW_H = 22;
  const OVERSCAN = 10;

  const units = $derived(unitsFor($unitPrefs, activity.sport, activity.sub_sport));
  const columns = $derived<Column[]>(
    EDITABLE.filter((s) => channels.includes(s as string)).map((s) =>
      columnFor(s, units, speedShow({ sport: activity.sport, sub_sport: activity.sub_sport, custom_sport: activity.custom_sport }, units)),
    ),
  );

  let length = $state(0);
  let streams = $state<Map<StreamKey, GridStream>>(new Map());
  /** Bumped when the grid's copy changes, to redraw the cells. */
  let tick = $state(0);
  let summary = $state<EditSummary>({ draft: false, edited: [] });
  let error = $state<string | null>(null);
  let busy = $state(false);

  /** A pool swim's lengths, with the draft's edits; null for other activities. */
  let pool = $state<PoolSwimView | null>(null);
  let showing = $state<"samples" | "lengths">("samples");

  let anomalies = $state<Anomaly[]>([]);
  let showFlags = $state(false);
  const flags = $derived(flagsByCell(anomalies));

  let sel = $state<CellRange | null>(null);
  let fillTo = $state<number | null>(null);
  let dragging: "select" | "fill" | null = null;
  /** The cell being typed into, with its text as it was. */
  let editing = $state<{ row: number; col: number; text: string; was: string } | null>(null);

  type Step = { ops: EditOp[]; undo: EditOp[]; reload: boolean };
  let undoStack = $state<Step[]>([]);
  let redoStack = $state<Step[]>([]);

  let scroller = $state<HTMLDivElement>();
  let editorEl = $state<HTMLElement>();
  let scrollTop = $state(0);
  let viewH = $state(300);
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN));
  const last = $derived(Math.min(length, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN));
  const rows = $derived(Array.from({ length: Math.max(0, last - first) }, (_, k) => first + k));

  function request(edits: EditsView): DataRequest {
    return {
      kind: "streams",
      activity: activity.id,
      channels: columns.map((c) => c.stream),
      x_axis: "time",
      window: null,
      max_points: 1_000_000,
      units: "watts",
      processing: { type: "unprocessed" },
      edits,
    };
  }

  function seriesOf(r: DecodedResult | undefined, s: StreamKey) {
    return r?.kind === "streams" ? r.series.find((x) => x.channel === s) : undefined;
  }

  async function load() {
    try {
      const [read, draft] = await resolve([request("none"), request("draft")]);
      if (draft.kind !== "streams") throw new Error(draft.kind === "error" ? draft.message : "no streams");
      length = draft.length;
      summary = await api.activityEdits(activity.id);
      const next = new Map<StreamKey, GridStream>();
      for (const c of columns) {
        next.set(c.stream, {
          values: dense(seriesOf(draft, c.stream), length),
          read: dense(seriesOf(read, c.stream), length),
          edited: new Uint8Array(length),
        });
      }
      for (const r of summary.edited) {
        const g = next.get(r.stream);
        if (g) g.edited.fill(1, r.start, r.end);
      }
      streams = next;
      pool = await api.activityPoolSwim(activity.id, "draft");
      tick++;
      error = null;
      if (showFlags) await findAnomalies();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(() => {
    draftActivity.set(activity.id);
    void load();
    const ro = new ResizeObserver(() => (viewH = scroller?.clientHeight ?? viewH));
    if (scroller) ro.observe(scroller);
    return () => {
      ro.disconnect();
      draftActivity.set(null);
      draftVersion.update((v) => v + 1);
    };
  });

  /** Sends edits to the draft, shows them at once, and lets the charts reload. */
  async function commit(step: Step, record = true) {
    busy = true;
    try {
      for (const op of step.ops) {
        if (op.op === "write") {
          const g = streams.get(op.stream);
          if (g) applyWrite(g, op);
        }
      }
      tick++;
      summary = await api.activityEditsDraft(activity.id, step.ops);
      if (record) {
        undoStack = [...undoStack, step];
        redoStack = [];
      }
      if (step.reload) await load();
      else if (showFlags) await findAnomalies();
      draftVersion.update((v) => v + 1);
    } catch (e) {
      error = errorMessage(e);
      await load();
    } finally {
      busy = false;
    }
  }

  async function undo() {
    const step = undoStack.at(-1);
    if (!step || busy) return;
    undoStack = undoStack.slice(0, -1);
    redoStack = [...redoStack, step];
    await commit({ ops: step.undo, undo: step.ops, reload: step.reload }, false);
  }

  async function redo() {
    const step = redoStack.at(-1);
    if (!step || busy) return;
    redoStack = redoStack.slice(0, -1);
    undoStack = [...undoStack, step];
    await commit(step, false);
  }

  /** Writes stored values into `col` from `row` on, as one step with others. */
  function writeStep(writes: { col: number; row: number; values: number[] }[]): Step {
    const ops: EditOp[] = [];
    const undos: EditOp[] = [];
    for (const w of writes) {
      const c = columns[w.col];
      const g = streams.get(c.stream);
      if (!g || w.values.length === 0) continue;
      const { op, undo } = writeEdits(c.stream, g, w.row, w.values);
      ops.push(op);
      undos.unshift(undo);
    }
    return { ops, undo: undos, reload: false };
  }

  function shownAt(col: number, row: number): number {
    void tick;
    const c = columns[col];
    const v = streams.get(c.stream)?.values[row] ?? NaN;
    return Number.isFinite(v) ? c.shown(v) : NaN;
  }

  function cellText(col: number, row: number): string {
    return columns[col].text(shownAt(col, row));
  }

  function isEdited(col: number, row: number): boolean {
    void tick;
    return streams.get(columns[col].stream)?.edited[row] === 1;
  }

  function inSel(col: number, row: number): boolean {
    if (!sel) return false;
    const s = ordered(sel);
    return row >= s.r0 && row <= s.r1 && col >= s.c0 && col <= s.c1;
  }

  function inFill(col: number, row: number): boolean {
    if (!sel || fillTo === null) return false;
    const s = ordered(sel);
    if (col < s.c0 || col > s.c1) return false;
    return fillTo > s.r1 ? row > s.r1 && row <= fillTo : row < s.r0 && row >= fillTo;
  }

  function showSelection(r: CellRange | null) {
    sel = r;
    if (r && $xAxis === "time") {
      const s = ordered(r);
      selection.set(s.r0 === s.r1 ? null : [s.r0, s.r1]);
    }
  }

  function cellDown(e: MouseEvent, col: number, row: number) {
    if (e.button !== 0) return;
    // Clicking away from a cell being edited keeps what was typed.
    if (editing) void commitEditing();
    scroller?.focus();
    if (e.shiftKey && sel) showSelection({ ...sel, r1: row, c1: col });
    else showSelection({ r0: row, c0: col, r1: row, c1: col });
    dragging = "select";
    e.preventDefault();
  }

  function cellEnter(col: number, row: number) {
    if (dragging === "select" && sel) showSelection({ ...sel, r1: row, c1: col });
    else if (dragging === "fill") fillTo = row;
  }

  function handleDown(e: MouseEvent) {
    dragging = "fill";
    fillTo = null;
    e.preventDefault();
    e.stopPropagation();
  }

  async function mouseUp(e: MouseEvent) {
    const was = dragging;
    dragging = null;
    if (was !== "fill" || !sel || fillTo === null) {
      fillTo = null;
      return;
    }
    const s = ordered(sel);
    const target = fillTo;
    fillTo = null;
    const down = target > s.r1;
    const count = down ? target - s.r1 : s.r0 - target;
    if (count <= 0) return;
    const writes = [];
    for (let col = s.c0; col <= s.c1; col++) {
      const c = columns[col];
      const seed = Array.from({ length: s.r1 - s.r0 + 1 }, (_, k) => shownAt(col, s.r0 + k));
      const shown = down ? fillValues(seed, count, e.altKey) : fillValues([...seed].reverse(), count, e.altKey).reverse();
      writes.push({ col, row: down ? s.r1 + 1 : target, values: shown.map((v) => (Number.isFinite(v) ? c.stored(v) : NaN)) });
    }
    showSelection({ r0: Math.min(s.r0, target), c0: s.c0, r1: Math.max(s.r1, target), c1: s.c1 });
    await commit(writeStep(writes));
  }

  /** Sets every cell of `range` to one shown value (null: a gap). */
  async function setRange(range: CellRange, shown: number | null) {
    const s = ordered(range);
    const n = s.r1 - s.r0 + 1;
    const writes = [];
    for (let col = s.c0; col <= s.c1; col++) {
      const v = shown === null ? NaN : columns[col].stored(shown);
      writes.push({ col, row: s.r0, values: Array(n).fill(v) });
    }
    await commit(writeStep(writes));
  }

  async function setSelection(shown: number | null) {
    if (sel) await setRange(sel, shown);
  }

  /** Opens a cell for typing, with its value. */
  function startEditing(row: number, col: number) {
    const text = cellText(col, row);
    editing = { row, col, text, was: text };
  }

  /** Closes the cell being typed into without keeping what was typed. */
  function cancelEditing() {
    editing = null;
    scroller?.focus();
  }

  /**
   * Keeps what was typed: in the cell edited, or in every selected cell
   * with `fill`. `move` then steps the selection, as Enter and Tab do.
   */
  async function commitEditing(how: { fill?: boolean; move?: [number, number] } = {}) {
    const ed = editing;
    if (!ed) return;
    editing = null;
    const v = columns[ed.col].parse(ed.text);
    if (v === undefined) {
      notify(`“${ed.text}” is not a ${columns[ed.col].label} value.`);
      scroller?.focus();
      return;
    }
    const cell = { r0: ed.row, c0: ed.col, r1: ed.row, c1: ed.col };
    const range = how.fill && sel ? sel : cell;
    if (how.move) moveTo(ed.row + how.move[0], ed.col + how.move[1], false);
    scroller?.focus();
    // Opening a cell and leaving it as it was edits nothing.
    if (ed.text.trim() === ed.was.trim() && range === cell) return;
    await setRange(range, v);
  }

  function editKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Enter") {
      e.preventDefault();
      void commitEditing({ fill: e.metaKey || e.ctrlKey, move: [e.shiftKey ? -1 : 1, 0] });
    } else if (e.key === "Tab") {
      e.preventDefault();
      void commitEditing({ move: [0, e.shiftKey ? -1 : 1] });
    } else if (e.key === "Escape") {
      e.preventDefault();
      cancelEditing();
    }
  }

  /** Focuses a cell's input as it opens, the caret after its text. */
  function focusEnd(node: HTMLInputElement) {
    node.focus();
    node.setSelectionRange(node.value.length, node.value.length);
  }

  function moveTo(row: number, col: number, extend: boolean) {
    row = Math.max(0, Math.min(length - 1, row));
    col = Math.max(0, Math.min(columns.length - 1, col));
    showSelection(extend && sel ? { ...sel, r1: row, c1: col } : { r0: row, c0: col, r1: row, c1: col });
    reveal(row, col);
  }

  /** Scrolls the grid so a cell shows, below the sticky header and beside the time column. */
  function reveal(row: number, col: number) {
    if (!scroller) return;
    const top = row * ROW_H;
    const view = scroller.clientHeight - ROW_H;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (top + ROW_H > scroller.scrollTop + view) scroller.scrollTop = top + ROW_H - view;
    const head = scroller.querySelector(".head");
    const timeCol = head?.children[0] as HTMLElement | undefined;
    const cell = head?.children[col + 1] as HTMLElement | undefined;
    if (!cell) return;
    const left = cell.offsetLeft - (timeCol?.offsetWidth ?? 0);
    const right = cell.offsetLeft + cell.offsetWidth;
    if (left < scroller.scrollLeft) scroller.scrollLeft = left;
    else if (right > scroller.scrollLeft + scroller.clientWidth) scroller.scrollLeft = right - scroller.clientWidth;
  }

  function keyDown(e: KeyboardEvent) {
    if (editing) return;
    const meta = e.metaKey || e.ctrlKey;
    if (meta && e.key.toLowerCase() === "z") {
      e.preventDefault();
      e.stopPropagation();
      if (e.shiftKey) void redo();
      else void undo();
      return;
    }
    if (!sel) return;
    const focus = { row: sel.r1, col: sel.c1 };
    const size = { rows: length, cols: columns.length, page: Math.max(1, Math.floor(viewH / ROW_H) - 1) };
    const to = cellAfterKey(e.key, focus, size, { meta, shift: e.shiftKey });
    if (to) {
      e.preventDefault();
      e.stopPropagation();
      // Shift extends the selection, but Shift+Tab steps left.
      moveTo(to.row, to.col, e.shiftKey && e.key !== "Tab");
      scroller?.focus();
    } else if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      void setSelection(null);
    } else if (e.key === "Enter" || e.key === "F2") {
      e.preventDefault();
      startEditing(focus.row, focus.col);
    }
  }

  /**
   * Keys pressed while focus has left the grid (a chart or a toolbar
   * button was clicked, or nothing has focus) still move through the
   * cells, unless something else takes them: a text field, the activity
   * list, or a handler that already used the key.
   */
  function windowKey(e: KeyboardEvent) {
    if (e.defaultPrevented || editing || !sel || !scroller) return;
    const active = document.activeElement;
    const free = !active || active === document.body || (editorEl?.contains(active) && !isTextEntry(active));
    if (!free || active === scroller) return;
    const meta = e.metaKey || e.ctrlKey;
    const size = { rows: length, cols: columns.length, page: Math.max(1, Math.floor(viewH / ROW_H) - 1) };
    if (e.key !== "Tab" && cellAfterKey(e.key, { row: sel.r1, col: sel.c1 }, size, { meta, shift: e.shiftKey })) {
      scroller.focus();
      keyDown(e);
    }
  }

  function selectedText(): string {
    if (!sel) return "";
    const s = ordered(sel);
    const out: string[][] = [];
    for (let row = s.r0; row <= s.r1; row++) {
      const line: string[] = [];
      for (let col = s.c0; col <= s.c1; col++) line.push(cellText(col, row));
      out.push(line);
    }
    return toTsv(out);
  }

  function onCopy(e: ClipboardEvent) {
    if (editing || !sel) return;
    e.preventDefault();
    e.clipboardData?.setData("text/plain", selectedText());
  }

  async function onPaste(e: ClipboardEvent) {
    if (editing || !sel) return;
    const text = e.clipboardData?.getData("text/plain");
    if (!text) return;
    e.preventDefault();
    const cells = fromTsv(text);
    const s = ordered(sel);
    // One pasted cell fills the whole selection; more paste from its top-left.
    const single = cells.length === 1 && cells[0].length === 1;
    const height = single ? s.r1 - s.r0 + 1 : Math.min(cells.length, length - s.r0);
    const width = single ? s.c1 - s.c0 + 1 : Math.min(cells[0].length, columns.length - s.c0);
    const writes = [];
    for (let dc = 0; dc < width; dc++) {
      const col = s.c0 + dc;
      const c = columns[col];
      const values: number[] = [];
      for (let dr = 0; dr < height; dr++) {
        const raw = single ? cells[0][0] : (cells[dr]?.[dc] ?? "");
        const v = c.parse(raw);
        if (v === undefined) {
          notify(`“${raw}” is not a ${c.label} value; nothing was pasted.`);
          return;
        }
        values.push(v === null ? NaN : c.stored(v));
      }
      writes.push({ col, row: s.r0, values });
    }
    showSelection({ r0: s.r0, c0: s.c0, r1: s.r0 + height - 1, c1: s.c0 + width - 1 });
    await commit(writeStep(writes));
  }

  /** The selected rows, or every row when one cell is selected. */
  function rowsOrAll(): [number, number] {
    if (!sel) return [0, length];
    const s = ordered(sel);
    return s.r0 === s.r1 ? [0, length] : [s.r0, s.r1 + 1];
  }

  async function askConstant() {
    if (!sel) return;
    const s = ordered(sel);
    const label = s.c0 === s.c1 ? columns[s.c0].label : "the selected columns";
    const text = await askText(`Set the selected cells of ${label} to`);
    if (text === null) return;
    const v = columns[s.c0].parse(text);
    if (v === undefined) return notify(`“${text}” is not a value.`);
    await setSelection(v);
  }

  async function revertSelection() {
    if (!sel) return;
    const s = ordered(sel);
    const ops: EditOp[] = [];
    const undos: EditOp[] = [];
    for (let col = s.c0; col <= s.c1; col++) {
      const c = columns[col];
      const g = streams.get(c.stream);
      if (!g) continue;
      const { op, undo } = revertEdits(c.stream, g, s.r0, s.r1 + 1);
      ops.push(op);
      undos.unshift(undo);
    }
    await commit({ ops, undo: undos, reload: false });
  }

  /** The step that rewrites distance from speed over `start..end`, undone from the grid's distance. */
  function distanceStep(start: number, end: number, before: Step | null): Step {
    const g = streams.get("distance");
    const undoDistance: EditOp[] = g ? [revertEdits("distance", g, start, length).undo] : [];
    return {
      ops: [...(before?.ops ?? []), { op: "distance_from_speed", start, end }],
      undo: [...undoDistance, ...(before?.undo ?? [])],
      reload: true,
    };
  }

  async function distanceFromSpeed() {
    if (!streams.has("speed")) return notify("This activity has no speed.");
    const [start, end] = rowsOrAll();
    await commit(distanceStep(start, end, null));
  }

  async function scaleToDistance() {
    const col = columns.findIndex((c) => c.stream === "speed");
    if (col < 0) return notify("This activity has no speed.");
    const dist = columnFor("distance", units, "speed");
    const [start, end] = rowsOrAll();
    const text = await askText(`Distance covered over ${start === 0 && end === length ? "the whole activity" : "the selected rows"}, as the treadmill showed it (${dist.label.replace(/^Distance /, "")})`);
    if (text === null) return;
    const shown = dist.parse(text);
    if (shown == null) return notify(`“${text}” is not a distance.`);
    const g = streams.get("speed")!;
    const scaled = scaledToDistance(Array.from(g.values.slice(start, end)), dist.stored(shown));
    const write = writeStep([{ col, row: start, values: scaled }]);
    await commit(streams.has("distance") ? distanceStep(start, end, write) : write);
  }

  /** A change to the lengths, undone by setting them back as they are. */
  async function lengthOp(op: EditOp) {
    if (!pool) return;
    const before = $state.snapshot(pool.swim);
    await commit({ ops: [op], undo: [{ op: "lengths", swim: before }], reload: true });
  }

  /** Shows a length's seconds on the charts and in the grid. */
  function pickSeconds(start: number, end: number) {
    const col = Math.max(0, columns.findIndex((c) => c.stream === "speed"));
    sel = { r0: start, c0: col, r1: Math.max(start, end - 1), c1: col };
    if ($xAxis === "time") selection.set([start, end]);
  }

  async function findAnomalies() {
    try {
      anomalies = await api.activityAnomalies(activity.id, { processing: { type: "processed" }, edits: "draft" });
      showFlags = true;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function jumpTo(a: Anomaly) {
    const col = columns.findIndex((c) => c.stream === a.channel);
    if (col < 0) return;
    showSelection({ r0: a.start, c0: col, r1: a.end - 1, c1: col });
    if (scroller) scroller.scrollTop = Math.max(0, a.start * ROW_H - viewH / 3);
    scroller?.focus();
  }

  async function save() {
    busy = true;
    try {
      await api.activityEditsSave(activity.id);
      summary = await api.activityEdits(activity.id);
      undoStack = [];
      redoStack = [];
      notify("Edits saved; metrics are being worked out again.");
      draftVersion.update((v) => v + 1);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function discard() {
    if (!(await askConfirm("Discard the edits not saved?", { action: "Discard", danger: true }))) return;
    await api.activityEditsDiscard(activity.id);
    undoStack = [];
    redoStack = [];
    await load();
    draftVersion.update((v) => v + 1);
  }

  async function close() {
    if (summary.draft && !(await askConfirm("Close with edits not saved? They stay as a draft for next time.", { action: "Close" }))) return;
    onclose();
  }

  const selectionLabel = $derived.by(() => {
    if (!sel) return "";
    const s = ordered(sel);
    const n = s.r1 - s.r0 + 1;
    return `${duration(s.r0)}${n > 1 ? ` – ${duration(s.r1)} (${n} s)` : ""}`;
  });
</script>

<svelte:window onmouseup={mouseUp} onkeydown={windowKey} />

<section class="editor" bind:this={editorEl}>
  <div class="toolbar row">
    <strong>Edit data</strong>
    {#if summary.draft}<span class="chip draft" title="Edits not saved yet: the charts above show them; the rest of the library does not">Draft</span>{/if}
    <span class="muted">{selectionLabel}</span>
    {#if pool}
      <span class="tabs">
        <button class:active={showing === "samples"} onclick={() => (showing = "samples")}>Samples</button>
        <button class:active={showing === "lengths"} onclick={() => (showing = "lengths")} title="The pool lengths the watch counted">
          Lengths{#if pool.flags.length} ({pool.flags.length} to check){/if}
        </button>
      </span>
    {/if}
    <span class="grow"></span>
    <button disabled={!sel || busy} onclick={askConstant} title="Set every selected cell to one value">Set to…</button>
    <button disabled={!sel || busy} onclick={revertSelection} title="Take the selected cells back to the values read from the file">Revert</button>
    {#if streams.has("speed")}
      <button disabled={busy} onclick={scaleToDistance} title="Scale speed so the distance comes to what a treadmill showed (the selected rows, or all), and work distance out again">Scale to distance…</button>
      {#if streams.has("distance")}
        <button disabled={busy} onclick={distanceFromSpeed} title="Work distance out again from speed (the selected rows, or all)">Distance from speed</button>
      {/if}
    {/if}
    <button disabled={busy} onclick={findAnomalies} title="Colour the cells the anomaly detectors flag, under the processing rules">Find anomalies</button>
    <button disabled={undoStack.length === 0 || busy} onclick={undo} title="Undo (⌘Z)">Undo</button>
    <button disabled={redoStack.length === 0 || busy} onclick={redo} title="Redo (⇧⌘Z)">Redo</button>
    <button disabled={!summary.draft || busy} onclick={discard}>Discard</button>
    <button class="primary" disabled={!summary.draft || busy} onclick={save}>Save</button>
    <button onclick={close}>Close</button>
  </div>
  {#if error}<p class="error">{error}</p>{/if}
  <div class="body">
    {#if pool && showing === "lengths"}
      <LengthsPanel view={pool} {units} {busy} onop={lengthOp} onpick={pickSeconds} />
    {/if}
    <div
      class="grid"
      class:hidden={pool !== null && showing === "lengths"}
      role="grid"
      tabindex="0"
      bind:this={scroller}
      onscroll={() => (scrollTop = scroller?.scrollTop ?? 0)}
      onkeydown={keyDown}
      oncopy={onCopy}
      onpaste={onPaste}
      style:--cols={columns.length}
    >
      <div class="head" role="row">
        <span class="time" role="columnheader">Time</span>
        {#each columns as c (c.stream)}<span role="columnheader">{c.label}</span>{/each}
      </div>
      <div class="spacer" style:height="{length * ROW_H}px">
        {#each rows as row (row)}
          <div class="line" role="row" style:top="{row * ROW_H}px">
            <span class="time">{duration(row)}</span>
            {#each columns as c, col (c.stream)}
              {@const flag = showFlags ? flags.get(c.stream)?.get(row) : undefined}
              <!-- svelte-ignore a11y_interactive_supports_focus -->
              <span
                role="gridcell"
                class:selected={inSel(col, row)}
                class:filling={inFill(col, row)}
                class:edited={isEdited(col, row)}
                class:flagged={flag !== undefined}
                title={flag ? ANOMALY_LABELS[flag] : isEdited(col, row) ? "Edited by hand" : undefined}
                onmousedown={(e) => cellDown(e, col, row)}
                onmouseenter={() => cellEnter(col, row)}
                ondblclick={() => startEditing(row, col)}
              >
                {#if editing && editing.row === row && editing.col === col}
                  <input
                    use:focusEnd
                    bind:value={editing.text}
                    onmousedown={(e) => e.stopPropagation()}
                    ondblclick={(e) => e.stopPropagation()}
                    onkeydown={editKey}
                    onblur={() => void commitEditing()}
                  />
                {:else}
                  {cellText(col, row)}
                {/if}
                {#if sel && row === ordered(sel).r1 && col === ordered(sel).c1}
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <span class="handle" title="Drag to fill (⌥ to repeat)" onmousedown={handleDown}></span>
                {/if}
              </span>
            {/each}
          </div>
        {/each}
      </div>
    </div>
    {#if showFlags}
      <aside class="flags">
        <div class="row">
          <strong>Anomalies ({anomalies.length})</strong>
          <span class="grow"></span>
          <button class="link" onclick={() => (showFlags = false)}>Hide</button>
        </div>
        {#if anomalies.length === 0}
          <p class="muted">Nothing flagged.</p>
        {/if}
        <ul>
          {#each anomalies as a, i (i)}
            <li>
              <button class="link" onclick={() => jumpTo(a)}>
                {duration(a.start)}{a.end - a.start > 1 ? `–${duration(a.end - 1)}` : ""}
                <span class="muted">{a.channel}</span> {ANOMALY_LABELS[a.kind]}
              </button>
            </li>
          {/each}
        </ul>
      </aside>
    {/if}
  </div>
</section>

<style>
  .editor {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
    border-top: 1px solid var(--border);
    background: var(--bg);
  }
  .toolbar {
    gap: 6px;
    padding: 6px 8px;
    flex-wrap: wrap;
  }
  .draft {
    background: var(--accent);
    color: var(--bg);
  }
  .tabs {
    display: inline-flex;
    gap: 2px;
  }
  .tabs .active {
    background: var(--accent);
    color: var(--bg);
  }
  .hidden {
    display: none;
  }
  .body {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .grid {
    flex: 1;
    overflow: auto;
    position: relative;
    outline: none;
    font-variant-numeric: tabular-nums;
    user-select: none;
  }
  .head,
  .line {
    display: grid;
    grid-template-columns: 70px repeat(var(--cols), minmax(90px, 1fr));
    height: 22px;
    align-items: center;
  }
  .head {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    font-weight: 600;
  }
  .spacer {
    position: relative;
  }
  .line {
    position: absolute;
    left: 0;
    right: 0;
  }
  .head span,
  .line span[role="gridcell"],
  .time {
    padding: 0 6px;
    overflow: hidden;
    white-space: nowrap;
    text-align: right;
    height: 100%;
    line-height: 22px;
    box-sizing: border-box;
    border-right: 1px solid var(--border);
    position: relative;
  }
  .time {
    color: var(--muted);
  }
  .edited {
    font-style: italic;
    color: var(--accent);
  }
  .flagged {
    background: color-mix(in srgb, var(--danger, #d33) 22%, transparent);
  }
  .filling {
    background: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .selected {
    background: color-mix(in srgb, var(--accent) 25%, transparent);
  }
  .handle {
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 7px;
    height: 7px;
    background: var(--accent);
    border: 1px solid var(--bg);
    cursor: crosshair;
    z-index: 1;
  }
  input {
    width: 100%;
    height: 100%;
    box-sizing: border-box;
    text-align: right;
    font: inherit;
  }
  .flags {
    width: 240px;
    overflow: auto;
    border-left: 1px solid var(--border);
    padding: 6px 8px;
  }
  .flags ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  .flags li button {
    text-align: left;
  }
</style>
