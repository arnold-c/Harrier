<script lang="ts">
  // Processing rules: whether anomalies are looked for and how hard,
  // whether they are filled in or only flagged, and how streams are
  // smoothed, for everything, then for sports, sub-sports and streams.
  // The most specific rule wins, setting by setting; a blank setting
  // comes from the rules under it. The preview draws a stream of an
  // activity as stored and as the rules being edited would make it.
  import { onMount } from "svelte";
  import * as d3 from "d3";
  import { api, errorMessage, inTauri, resolve } from "../../api/client";
  import type { Activity, Anomaly, FixMode, ProcessingOptions, ProcessingParams, ProcessingRule, RulesRecompute, SmoothMethod, Sport, StreamChannel } from "../../api/client";
  import type { DecodedSeries } from "../../api/raw";
  import { SPORT_LABELS } from "../../lib/format";
  import { DEFAULTS, FIX_LABELS, RULE_STREAMS, RULE_STREAM_LABELS, SMOOTH_LABELS, cleanOptions, newRule } from "../../lib/processing";
  import { selectedActivity } from "../../state/context";
  import { Feedback } from "./feedback.svelte";
  import FeedbackLine from "./FeedbackLine.svelte";
  import MetricsRecompute from "./MetricsRecompute.svelte";

  const feedback = new Feedback();
  let options = $state<ProcessingOptions>({ global: {}, rules: [] });
  let saved = $state("");
  const dirty = $derived(JSON.stringify(cleanOptions(options)) !== saved);
  let recompute = $state<RulesRecompute>("immediately");
  /** Bumped when saved rules may have put metrics out of date. */
  let savedVersion = $state(0);

  let recent = $state<Activity[]>([]);
  let previewId = $state<number | null>(null);
  let previewStream = $state<StreamChannel>("hr");
  let before = $state<DecodedSeries | null>(null);
  let after = $state<DecodedSeries | null>(null);
  let flagged = $state<Anomaly[]>([]);
  let previewError = $state<string | null>(null);

  onMount(async () => {
    if (!inTauri()) return;
    await feedback.run(async () => {
      const o = await api.processingOptionsGet();
      options = { global: o.global ?? {}, rules: o.rules ?? [] };
      saved = JSON.stringify(cleanOptions(options));
      recompute = await api.processingRecomputeGet();
      recent = await api.listActivities({ limit: 30 });
      previewId = $selectedActivity ?? recent[0]?.id ?? null;
    });
  });

  function save() {
    const next = cleanOptions(options);
    const ok =
      recompute === "immediately"
        ? "Saved; the metrics of the activities the change affects are being worked out again."
        : "Saved; the metrics of the activities the change affects are out of date until you recompute them.";
    feedback.run(async () => {
      await api.processingOptionsSet(next);
      saved = JSON.stringify(next);
      savedVersion += 1;
    }, ok);
  }

  function setRecompute(when: RulesRecompute) {
    feedback.run(async () => {
      await api.processingRecomputeSet(when);
      recompute = when;
    });
  }

  function setGlobal(change: ProcessingParams) {
    options.global = { ...options.global, ...change };
  }

  function setRule(i: number, change: Partial<ProcessingRule>) {
    options.rules = options.rules!.map((r, k) => (k === i ? { ...r, ...change } : r));
  }

  function setParams(i: number, change: ProcessingParams) {
    const r = options.rules![i];
    setRule(i, { params: { ...r.params, ...change } });
  }

  /** A number typed in a field, or null for a blank one. */
  function number(e: Event): number | null {
    const raw = (e.target as HTMLInputElement).value.trim();
    const v = Number(raw);
    return raw !== "" && Number.isFinite(v) ? v : null;
  }

  /** The tri-state of a "look for anomalies" select: inherit, yes or no. */
  function detectValue(p: ProcessingParams): string {
    return p.detect == null ? "" : p.detect ? "yes" : "no";
  }

  function detectFrom(v: string): boolean | null {
    return v === "" ? null : v === "yes";
  }

  function smoothingFrom(method: string, window: number | null, current: ProcessingParams["smoothing"]): ProcessingParams["smoothing"] {
    if (method === "") return null;
    return { method: method as SmoothMethod, window_s: Math.max(0, Math.round(window ?? current?.window_s ?? 5)) };
  }

  const sports = Object.keys(SPORT_LABELS) as Sport[];

  async function preview() {
    const id = previewId;
    if (id === null || !inTauri()) return;
    const trial = cleanOptions(options);
    const request = (processing: { type: "unprocessed" } | { type: "trial"; options: ProcessingOptions }) => ({
      kind: "streams" as const,
      activity: id,
      channels: [previewStream],
      x_axis: "time" as const,
      window: null,
      max_points: 2000,
      units: "watts" as const,
      processing,
    });
    try {
      const [raw, processed] = await resolve([request({ type: "unprocessed" }), request({ type: "trial", options: trial })]);
      before = raw.kind === "streams" ? (raw.series[0] ?? null) : null;
      after = processed.kind === "streams" ? (processed.series[0] ?? null) : null;
      flagged = (await api.activityAnomalies(id, { processing: { type: "trial", options: trial }, edits: "saved" })).filter(
        (a) => a.channel === previewStream,
      );
      previewError = before ? null : "The activity has no such stream.";
    } catch (e) {
      previewError = errorMessage(e);
    }
  }

  $effect(() => {
    void previewId;
    void previewStream;
    void JSON.stringify(options);
    const t = setTimeout(() => void preview(), 300);
    return () => clearTimeout(t);
  });

  const W = 640;
  const H = 160;
  const paths = $derived.by(() => {
    if (!before) return null;
    const all = [before, after].filter((s): s is DecodedSeries => s !== null);
    const xs = all.flatMap((s) => Array.from(s.x));
    const ys = all.flatMap((s) => Array.from(s.y).filter(Number.isFinite));
    if (!xs.length || !ys.length) return null;
    const x = d3.scaleLinear().domain(d3.extent(xs) as [number, number]).range([4, W - 4]);
    const y = d3.scaleLinear().domain(d3.extent(ys) as [number, number]).nice().range([H - 4, 4]);
    const pathOf = (s: DecodedSeries) =>
      d3
        .line<number>()
        .defined((v) => Number.isFinite(v))
        .x((_, i) => x(s.x[i]))
        .y((v) => y(v))(Array.from(s.y)) ?? "";
    const b = pathOf(before);
    const a = after ? pathOf(after) : "";
    const marks = flagged.map((f) => ({ x0: x(f.start), x1: Math.max(x(f.end), x(f.start) + 2) }));
    return { b, a, marks };
  });
</script>

<h3>Processing</h3>
<p class="muted">
  How streams are checked and cleaned as they load. Stored streams stay as read from the file, so changing a rule
  changes every activity it covers, and their metrics are worked out again, at once or when you ask. By default
  anomalies are only flagged, for review in an activity's Edit data, and nothing is smoothed.
</p>
<FeedbackLine {feedback} />

<table class="rules">
  <thead>
    <tr>
      <th>Applies to</th>
      <th>Find anomalies</th>
      <th title="Robust standard deviations from the local median before a sample is a spike; lower finds more">Sensitivity</th>
      <th>Anomalies</th>
      <th>Smoothing</th>
      <th></th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td><strong>Everything</strong></td>
      <td>
        <select value={detectValue(options.global ?? {})} onchange={(e) => setGlobal({ detect: detectFrom((e.target as HTMLSelectElement).value) })}>
          <option value="">Default (yes)</option>
          <option value="yes">Yes</option>
          <option value="no">No</option>
        </select>
      </td>
      <td>
        <input class="num" type="number" min="0.5" max="20" step="0.5" placeholder={String(DEFAULTS.sensitivity)} value={options.global?.sensitivity ?? ""} onchange={(e) => setGlobal({ sensitivity: number(e) })} />
      </td>
      <td>
        <select value={options.global?.fix ?? ""} onchange={(e) => setGlobal({ fix: ((e.target as HTMLSelectElement).value || null) as FixMode | null })}>
          <option value="">Default (flag)</option>
          {#each Object.entries(FIX_LABELS) as [k, label] (k)}<option value={k}>{label}</option>{/each}
        </select>
      </td>
      <td class="smooth">
        <select value={options.global?.smoothing?.method ?? ""} onchange={(e) => setGlobal({ smoothing: smoothingFrom((e.target as HTMLSelectElement).value, null, options.global?.smoothing) })}>
          <option value="">Default (none)</option>
          {#each Object.entries(SMOOTH_LABELS) as [k, label] (k)}<option value={k}>{label}</option>{/each}
        </select>
        {#if options.global?.smoothing && options.global.smoothing.method !== "none"}
          <input class="num" type="number" min="2" max="600" step="1" title="Window, seconds" value={options.global.smoothing.window_s} onchange={(e) => setGlobal({ smoothing: smoothingFrom(options.global!.smoothing!.method, number(e), options.global?.smoothing) })} /> s
        {/if}
      </td>
      <td></td>
    </tr>
    {#each options.rules ?? [] as rule, i (i)}
      <tr>
        <td class="scope">
          <select title="Sport" value={rule.sport ?? ""} onchange={(e) => setRule(i, { sport: ((e.target as HTMLSelectElement).value || null) as Sport | null })}>
            <option value="">Any sport</option>
            {#each sports as s (s)}<option value={s}>{SPORT_LABELS[s]}</option>{/each}
          </select>
          {#if rule.sport}
            <input class="sub" placeholder="any sub-sport" title="Sub-sport, by its FIT name, such as treadmill or lap_swimming" value={rule.sub_sport ?? ""} onchange={(e) => setRule(i, { sub_sport: (e.target as HTMLInputElement).value.trim() || null })} />
          {/if}
          <select title="Stream" value={rule.channel ?? ""} onchange={(e) => setRule(i, { channel: ((e.target as HTMLSelectElement).value || null) as StreamChannel | null })}>
            <option value="">Every stream</option>
            {#each RULE_STREAMS as s (s)}<option value={s}>{RULE_STREAM_LABELS[s]}</option>{/each}
          </select>
        </td>
        <td>
          <select value={detectValue(rule.params)} onchange={(e) => setParams(i, { detect: detectFrom((e.target as HTMLSelectElement).value) })}>
            <option value="">Inherit</option>
            <option value="yes">Yes</option>
            <option value="no">No</option>
          </select>
        </td>
        <td>
          <input class="num" type="number" min="0.5" max="20" step="0.5" placeholder="inherit" value={rule.params.sensitivity ?? ""} onchange={(e) => setParams(i, { sensitivity: number(e) })} />
        </td>
        <td>
          <select value={rule.params.fix ?? ""} onchange={(e) => setParams(i, { fix: ((e.target as HTMLSelectElement).value || null) as FixMode | null })}>
            <option value="">Inherit</option>
            {#each Object.entries(FIX_LABELS) as [k, label] (k)}<option value={k}>{label}</option>{/each}
          </select>
        </td>
        <td class="smooth">
          <select value={rule.params.smoothing?.method ?? ""} onchange={(e) => setParams(i, { smoothing: smoothingFrom((e.target as HTMLSelectElement).value, null, rule.params.smoothing) })}>
            <option value="">Inherit</option>
            {#each Object.entries(SMOOTH_LABELS) as [k, label] (k)}<option value={k}>{label}</option>{/each}
          </select>
          {#if rule.params.smoothing && rule.params.smoothing.method !== "none"}
            <input class="num" type="number" min="2" max="600" step="1" title="Window, seconds" value={rule.params.smoothing.window_s} onchange={(e) => setParams(i, { smoothing: smoothingFrom(rule.params.smoothing!.method, number(e), rule.params.smoothing) })} /> s
          {/if}
        </td>
        <td><button class="link" title="Remove this rule" onclick={() => (options.rules = options.rules!.filter((_, k) => k !== i))}>Remove</button></td>
      </tr>
    {/each}
  </tbody>
</table>
<div class="row actions">
  <button onclick={() => (options.rules = [...(options.rules ?? []), newRule()])}>Add rule</button>
  <span class="grow"></span>
  {#if dirty}<span class="muted">Not saved</span>{/if}
  <button class="primary" disabled={!dirty} onclick={save}>Save rules</button>
</div>
<div class="fields">
  <label>When rules change
    <select value={recompute} onchange={(e) => setRecompute((e.target as HTMLSelectElement).value as RulesRecompute)}>
      <option value="immediately">Recompute metrics at once</option>
      <option value="on_request">Wait until I recompute</option>
    </select>
  </label>
  <div class="field">Metrics <MetricsRecompute version={savedVersion} /></div>
</div>
<p class="muted">
  Only activities whose streams a change affects are out of date: those of the sports, sub-sports and streams the
  changed rules cover. A rule that only flags anomalies changes no metric. Charts show the rules as saved at once,
  whether or not metrics wait.
</p>
<p class="muted">
  A rule naming a stream beats one naming only a sport; within those, one naming a sub-sport beats one naming only its
  sport. Smoothing lowers peaks, so it also lowers best efforts and critical power.
</p>

<h4>Preview</h4>
<div class="row preview-pick">
  <select title="Activity" value={previewId ?? ""} onchange={(e) => (previewId = Number((e.target as HTMLSelectElement).value) || null)}>
    {#if previewId !== null && !recent.some((a) => a.id === previewId)}<option value={previewId}>Selected activity</option>{/if}
    {#each recent as a (a.id)}<option value={a.id}>{a.name} · {a.start_utc.slice(0, 10)}</option>{/each}
  </select>
  <select title="Stream" bind:value={previewStream}>
    {#each RULE_STREAMS as s (s)}<option value={s}>{RULE_STREAM_LABELS[s]}</option>{/each}
  </select>
  <span class="muted">{flagged.length} flagged</span>
</div>
{#if previewError}
  <p class="muted">{previewError}</p>
{:else if paths}
  <svg class="preview" viewBox="0 0 {W} {H}" preserveAspectRatio="none" role="img" aria-label="The stream as stored and as the rules make it">
    {#each paths.marks as m, i (i)}<rect x={m.x0} width={m.x1 - m.x0} y="0" height={H} class="mark" />{/each}
    <path d={paths.b} class="before" />
    <path d={paths.a} class="after" />
  </svg>
  <p class="muted legend"><span class="key before-key"></span> as stored <span class="key after-key"></span> with these rules <span class="key mark-key"></span> flagged</p>
{/if}

<style>
  .rules {
    width: 100%;
    border-collapse: collapse;
  }
  .rules th,
  .rules td {
    text-align: left;
    padding: 3px 4px;
    vertical-align: middle;
  }
  .scope {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .sub {
    width: 9em;
  }
  .num {
    width: 5em;
  }
  .smooth {
    white-space: nowrap;
  }
  .actions {
    margin: 6px 0;
  }
  .preview-pick {
    gap: 6px;
    margin-bottom: 6px;
  }
  .preview {
    width: 100%;
    height: 160px;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .before {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .after {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  .mark {
    fill: color-mix(in srgb, var(--danger, #d33) 25%, transparent);
  }
  .legend {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .key {
    display: inline-block;
    width: 14px;
    height: 3px;
  }
  .before-key {
    background: var(--muted);
  }
  .after-key {
    background: var(--accent);
  }
  .mark-key {
    height: 10px;
    background: color-mix(in srgb, var(--danger, #d33) 25%, transparent);
  }
</style>
