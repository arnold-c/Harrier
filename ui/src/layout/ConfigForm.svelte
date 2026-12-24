<script module lang="ts">
  /** Numbers the forms, so each one's suggestion lists have their own ids. */
  let nextForm = 0;
</script>

<script lang="ts">
  // A settings form generated from a chart's config schema.
  import { onMount } from "svelte";
  import { api, inTauri } from "../api/client";
  import type { Exercise } from "../api/client";
  import type { ChartContext, JSONSchema } from "../charts/types";
  import { metricInfos } from "../lib/metrics";
  import StreamPanels from "./StreamPanels.svelte";
  import StreamPicker from "./StreamPicker.svelte";
  import ColourSetting from "./ColourSetting.svelte";
  import StreamColours from "./StreamColours.svelte";
  import { streamColour } from "../charts/util";
  import type { StreamKey } from "../api/bindings";
  import { settingNumber } from "./page";

  // `ctx` lets stream pickers offer what the current activity has.
  let {
    schema,
    value,
    onchange,
    ctx,
  }: {
    schema: JSONSchema;
    value: Record<string, unknown>;
    onchange: (v: Record<string, unknown>) => void;
    ctx?: ChartContext;
  } = $props();

  let exercises = $state<Exercise[]>([]);
  onMount(() => {
    if (inTauri() && Object.values(schema.properties ?? {}).some((p) => p.format === "exercise")) {
      api.exercisesList().then((e) => (exercises = e));
    }
  });

  function set(key: string, v: unknown) {
    onchange({ ...value, [key]: v });
  }

  function toggle(key: string, item: string | number, on: boolean) {
    const list = Array.isArray(value[key]) ? (value[key] as (string | number)[]) : [];
    set(key, on ? [...new Set([...list, item])] : list.filter((x) => x !== item));
  }

  const label = (key: string, s: JSONSchema) => s.title ?? key;
  /** Keeps this form's suggestion lists apart from other forms'. */
  const formId = `config-form-${nextForm++}`;

  /** The streams the form's panels setting shows, for colouring them. */
  const panelStreams = $derived.by((): StreamKey[] => {
    const key = Object.entries(schema.properties ?? {}).find(([, p]) => p.format === "channel-groups")?.[0];
    const panels = key ? value[key] : null;
    return Array.isArray(panels) ? [...new Set(panels.filter(Array.isArray).flat() as StreamKey[])] : [];
  });

  /** The settings that apply to the current choices. */
  const shown = $derived(Object.entries(schema.properties ?? {}).filter(([, s]) => s.visible?.(value) ?? true));

  const colours = (v: unknown): Record<string, string> =>
    v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, string>) : {};
</script>

<div class="form">
  {#each shown as [key, s] (key)}
    {#if s.format === "channel-groups"}
      <!-- Not a <label>: it holds several controls. -->
      <div class="field">
        <span>{label(key, s)}</span>
        <StreamPanels value={value[key]} onchange={(v) => set(key, v)} {ctx} />
      </div>
    {:else if s.format === "streams"}
      <div class="field">
        <span>{label(key, s)}</span>
        <StreamPicker value={value[key]} onchange={(v) => set(key, v)} {ctx} label={label(key, s)} />
      </div>
    {:else if s.format === "stream-colours"}
      <div class="field">
        <span>{label(key, s)}</span>
        <StreamColours keys={panelStreams} value={colours(value[key])} fallback={streamColour} onchange={(v) => set(key, v)} />
      </div>
    {:else if s.format === "colour"}
      <div class="field">
        <span>{label(key, s)}</span>
        <ColourSetting value={value[key]} onchange={(v) => set(key, v)} {ctx} label={label(key, s)} />
      </div>
    {:else}
    <label class="field">
      <span>{label(key, s)}</span>
      {#if s.type === "boolean"}
        <input type="checkbox" checked={Boolean(value[key])} onchange={(e) => set(key, (e.target as HTMLInputElement).checked)} />
      {:else if s.format === "metric" && s.type === "array"}
        <select multiple size="6" onchange={(e) => set(key, [...(e.target as HTMLSelectElement).selectedOptions].map((o) => o.value))}>
          {#each $metricInfos as m (m.key)}
            <option value={m.key} selected={Array.isArray(value[key]) && (value[key] as string[]).includes(m.key)}>{m.name}</option>
          {/each}
        </select>
      {:else if s.format === "metric"}
        <select value={value[key]} onchange={(e) => set(key, (e.target as HTMLSelectElement).value)}>
          {#if key === "sort"}<option value="date">Date</option>{/if}
          {#each $metricInfos as m (m.key)}
            <option value={m.key}>{m.name} ({m.group})</option>
          {/each}
        </select>
      {:else if s.format === "exercise"}
        <select value={value[key]} onchange={(e) => set(key, (e.target as HTMLSelectElement).value)}>
          {#each exercises as ex (ex.key)}
            <option value={ex.key}>{ex.name}</option>
          {/each}
        </select>
      {:else if s.type === "array" && s.items?.enum}
        <span class="checks">
          {#each s.items.enum as item, i (item)}
            <label class="muted">
              <input
                type="checkbox"
                checked={Array.isArray(value[key]) && (value[key] as unknown[]).includes(item)}
                onchange={(e) => toggle(key, item, (e.target as HTMLInputElement).checked)}
              />
              {s.items.enumTitles?.[i] ?? item}
            </label>
          {/each}
        </span>
      {:else if s.enum}
        <select
          value={String(value[key])}
          onchange={(e) => {
            const raw = (e.target as HTMLSelectElement).value;
            set(key, s.type === "number" || s.type === "integer" ? Number(raw) : raw);
          }}
        >
          {#each s.enum as option, i (option)}
            <option value={String(option)}>{s.enumTitles?.[i] ?? option}</option>
          {/each}
        </select>
      {:else if s.type === "number" || s.type === "integer"}
        <input
          type="number"
          min={s.minimum}
          max={s.maximum}
          step={s.type === "integer" ? 1 : "any"}
          list={s.examples ? `${formId}-${key}` : undefined}
          value={value[key] as number}
          onchange={(e) => {
            const input = e.target as HTMLInputElement;
            const v = settingNumber(s, input.value);
            if (v === null) input.value = String(value[key] ?? "");
            else set(key, v);
          }}
        />
        {#if s.examples}
          <datalist id={`${formId}-${key}`}>
            {#each s.examples as x (x)}<option value={x}></option>{/each}
          </datalist>
        {/if}
      {:else}
        <input value={(value[key] as string) ?? ""} onchange={(e) => set(key, (e.target as HTMLInputElement).value)} />
      {/if}
    </label>
    {/if}
  {/each}
</div>

<style>
  .form {
    display: grid;
    gap: 8px;
  }
  .field {
    display: grid;
    grid-template-columns: 140px 1fr;
    gap: 8px;
    align-items: center;
  }
  div.field {
    align-items: start;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
</style>
