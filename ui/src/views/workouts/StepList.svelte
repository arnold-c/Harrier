<script lang="ts">
  // The step editor: one level of a workout's steps and repeat blocks,
  // nesting itself for blocks. Edits go through the pure tree updates in
  // lib/workouts.ts on the whole tree (`root`), so every level reports the
  // full new tree.
  import type { Sport, StepLength, StepTarget, WorkoutItem, WorkoutStep, ZoneKind, ZoneRef } from "../../api/bindings";
  import {
    INTENSITIES,
    INTENSITY_COLOURS,
    INTENSITY_LABELS,
    TARGET_REFS,
    TARGET_TYPES,
    appendAt,
    blockItem,
    moveAt,
    newTarget,
    pacePer,
    paceText,
    parseClock,
    removeAt,
    stepItem,
    updateAt,
    type Path,
    type TargetType,
  } from "../../lib/workouts";
  import { duration } from "../../lib/format";
  import StepList from "./StepList.svelte";

  let {
    root,
    path = [],
    sport,
    readonly = false,
    onchange,
  }: { root: WorkoutItem[]; path?: Path; sport: Sport; readonly?: boolean; onchange: (items: WorkoutItem[]) => void } =
    $props();

  const items = $derived(path.reduce<WorkoutItem[]>((list, i) => {
    const item = list[i];
    return item?.type === "block" ? item.items : [];
  }, root));

  const at = (i: number): Path => [...path, i];
  const set = (i: number, f: (item: WorkoutItem) => WorkoutItem) => onchange(updateAt(root, at(i), f));
  const setStep = (i: number, patch: Partial<WorkoutStep>) => set(i, (item) => ({ ...item, ...patch }) as WorkoutItem);
  const num = (e: Event) => Number((e.target as HTMLInputElement).value);
  const text = (e: Event) => (e.target as HTMLInputElement | HTMLSelectElement).value;

  function setLength(i: number, step: WorkoutStep, kind: StepLength["kind"]) {
    const length: StepLength =
      kind === "time"
        ? { kind, seconds: 600 }
        : kind === "distance"
          ? { kind, metres: sport === "swim" ? 100 : 1000 }
          : kind === "reps"
            ? { kind, reps: 8 }
            : { kind };
    if (kind !== step.length.kind) setStep(i, { length });
  }

  function setTargetType(i: number, type: TargetType | "") {
    setStep(i, { target: type ? newTarget(type, sport) : null });
  }

  function setTarget(i: number, t: StepTarget, patch: Partial<StepTarget>) {
    setStep(i, { target: { ...t, ...patch } });
  }

  /** Pace typed as m:ss for one end of a speed range. */
  function setPace(i: number, t: StepTarget, end: "low" | "high", value: string) {
    const secs = parseClock(value);
    if (!secs) return;
    // Slower pace is the lower speed; the inputs are labelled fast and slow.
    setTarget(i, t, { range: { ...t.range, [end]: pacePer(sport) / secs } });
  }

  function setCadence(i: number, step: WorkoutStep, end: "low" | "high", value: string) {
    const v = Number(value);
    if (!value.trim()) return setStep(i, { cadence: null });
    const c = step.cadence ?? { low: v, high: v };
    setStep(i, { cadence: { ...c, [end]: v } });
  }
</script>

<div class="steps" class:nested={path.length > 0}>
  {#each items as item, i (i)}
    {#if item.type === "block"}
      <div class="block">
        <div class="row head">
          <input
            class="label"
            placeholder="Block label (Warmup, Main…)"
            value={item.label ?? ""}
            disabled={readonly}
            onchange={(e) => set(i, (b) => ({ ...b, label: text(e) || null }))}
          />
          <label class="muted">× <input type="number" min="1" class="small-num" value={item.repeat} disabled={readonly} onchange={(e) => set(i, (b) => ({ ...b, repeat: Math.max(1, num(e)) }))} /></label>
          {#if !readonly}
            <button title="Move up" onclick={() => onchange(moveAt(root, at(i), -1))}>↑</button>
            <button title="Move down" onclick={() => onchange(moveAt(root, at(i), 1))}>↓</button>
            <button title="Remove block" onclick={() => onchange(removeAt(root, at(i)))}>✕</button>
          {/if}
        </div>
        <StepList {root} path={at(i)} {sport} {readonly} {onchange} />
      </div>
    {:else}
      {@const step = item}
      <div class="step" style:border-left-color={INTENSITY_COLOURS[step.intensity ?? "active"]}>
        <div class="row">
          <input class="label" placeholder="Label" value={step.label ?? ""} disabled={readonly} onchange={(e) => setStep(i, { label: text(e) || null })} />
          <select value={step.length.kind} disabled={readonly} onchange={(e) => setLength(i, step, text(e) as StepLength["kind"])}>
            <option value="time">Time</option>
            <option value="distance">Distance</option>
            <option value="reps">Reps</option>
            <option value="open">Until lap</option>
          </select>
          {#if step.length.kind === "time"}
            <input
              class="small"
              value={duration(step.length.seconds)}
              disabled={readonly}
              title="m:ss or h:mm:ss"
              onchange={(e) => {
                const s = parseClock(text(e));
                if (s !== null) setStep(i, { length: { kind: "time", seconds: s } });
              }}
            />
          {:else if step.length.kind === "distance"}
            {@const per = sport === "swim" ? 1 : 1000}
            <input
              class="small-num"
              type="number"
              step="any"
              value={+(step.length.metres / per).toFixed(3)}
              disabled={readonly}
              onchange={(e) => setStep(i, { length: { kind: "distance", metres: num(e) * per } })}
            />
            <span class="muted">{per === 1 ? "m" : "km"}</span>
          {:else if step.length.kind === "reps"}
            <input class="small-num" type="number" min="1" value={step.length.reps} disabled={readonly} onchange={(e) => setStep(i, { length: { kind: "reps", reps: Math.max(1, Math.round(num(e))) } })} />
          {/if}
          <select value={step.intensity ?? "active"} disabled={readonly} onchange={(e) => setStep(i, { intensity: text(e) as WorkoutStep["intensity"] })}>
            {#each INTENSITIES as k (k)}<option value={k}>{INTENSITY_LABELS[k]}</option>{/each}
          </select>
          {#if !readonly}
            <span class="grow"></span>
            <button title="Move up" onclick={() => onchange(moveAt(root, at(i), -1))}>↑</button>
            <button title="Move down" onclick={() => onchange(moveAt(root, at(i), 1))}>↓</button>
            <button title="Remove step" onclick={() => onchange(removeAt(root, at(i)))}>✕</button>
          {/if}
        </div>
        <div class="row">
          <select value={step.target?.kind.type ?? ""} disabled={readonly} onchange={(e) => setTargetType(i, text(e) as TargetType | "")}>
            <option value="">No target</option>
            {#each TARGET_TYPES as t (t.type)}<option value={t.type}>{t.label}</option>{/each}
          </select>
          {#if step.target}
            {@const t = step.target}
            {#if t.kind.type === "zone"}
              <select value={t.kind.zone_kind} disabled={readonly} onchange={(e) => setTarget(i, t, { kind: { type: "zone", zone_kind: text(e) as ZoneKind } })}>
                <option value="power">Power zone</option>
                <option value="hr">HR zone</option>
                <option value="pace">Pace zone</option>
              </select>
            {:else if t.kind.type === "percent"}
              <select value={t.kind.of} disabled={readonly} onchange={(e) => setTarget(i, t, { kind: { type: "percent", of: text(e) as ZoneRef } })}>
                {#each TARGET_REFS as r (r.ref)}<option value={r.ref}>{r.label}</option>{/each}
              </select>
            {/if}
            {#if t.kind.type === "speed" && sport !== "bike"}
              <input class="small" title="Fast pace (m:ss)" value={paceText(t.range.high, pacePer(sport))} disabled={readonly} onchange={(e) => setPace(i, t, "high", text(e))} />
              –
              <input class="small" title="Slow pace (m:ss)" value={paceText(t.range.low, pacePer(sport))} disabled={readonly} onchange={(e) => setPace(i, t, "low", text(e))} />
              <span class="muted">{pacePer(sport) === 100 ? "/100m" : "/km"}</span>
            {:else}
              {@const k = t.kind.type === "speed" ? 3.6 : 1}
              <input class="small-num" type="number" step="any" value={+(t.range.low * k).toFixed(2)} disabled={readonly} onchange={(e) => setTarget(i, t, { range: { ...t.range, low: num(e) / k } })} />
              –
              <input class="small-num" type="number" step="any" value={+(t.range.high * k).toFixed(2)} disabled={readonly} onchange={(e) => setTarget(i, t, { range: { ...t.range, high: num(e) / k } })} />
              {#if t.kind.type === "speed"}<span class="muted">km/h</span>{/if}
              {#if t.kind.type === "percent"}<span class="muted">%</span>{/if}
            {/if}
            <label class="muted"><input type="checkbox" checked={t.ramp ?? false} disabled={readonly} onchange={(e) => setTarget(i, t, { ramp: (e.target as HTMLInputElement).checked })} /> ramp</label>
          {/if}
          <span class="muted">cadence</span>
          <input class="small-num" type="number" placeholder="–" value={step.cadence?.low ?? ""} disabled={readonly} onchange={(e) => setCadence(i, step, "low", text(e))} />
          <input class="small-num" type="number" placeholder="–" value={step.cadence?.high ?? ""} disabled={readonly} onchange={(e) => setCadence(i, step, "high", text(e))} />
        </div>
        <div class="row">
          <input class="note" placeholder="Note" value={step.note ?? ""} disabled={readonly} onchange={(e) => setStep(i, { note: text(e) || null })} />
        </div>
      </div>
    {/if}
  {/each}
  {#if !readonly}
    <div class="row add">
      <button onclick={() => onchange(appendAt(root, path, stepItem()))}>+ Step</button>
      <button onclick={() => onchange(appendAt(root, path, blockItem()))}>+ Repeat</button>
    </div>
  {/if}
</div>

<style>
  .steps {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .steps.nested {
    margin-left: 14px;
  }
  .block {
    border: 1px dashed var(--border);
    border-radius: 6px;
    padding: 4px;
  }
  .step {
    border: 1px solid var(--border);
    border-left: 4px solid var(--accent);
    border-radius: 4px;
    padding: 3px 4px;
    display: flex;
    flex-direction: column;
    gap: 3px;
    background: var(--panel);
  }
  .row {
    display: flex;
    gap: 4px;
    align-items: center;
    flex-wrap: wrap;
  }
  .label {
    width: 140px;
  }
  .note {
    flex: 1;
  }
  .small {
    width: 64px;
  }
  .small-num {
    width: 60px;
  }
  .add {
    margin-top: 2px;
  }
</style>
