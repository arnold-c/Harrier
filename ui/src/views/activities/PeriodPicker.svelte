<script lang="ts">
  // Searchable hierarchical dropdown for filtering the Activities list by
  // "All years", a calendar year, or an Overview season / training block / phase.
  import { tick } from "svelte";
  import type { Season } from "../../api/bindings";
  import { escapeClose } from "../../lib/escape";
  import {
    buildPeriodOptions,
    filterPeriodOptions,
    periodKey,
    periodOptionTitle,
    periodsEqual,
  } from "../../lib/period-picker";
  import type { PeriodOption, PeriodValue } from "../../lib/period-picker";

  let {
    value,
    years,
    seasons,
    onselect,
  }: {
    value: PeriodValue;
    years: string[];
    seasons: Season[];
    onselect: (next: PeriodValue) => void;
  } = $props();

  let open = $state(false);
  let query = $state("");
  let activeIndex = $state(0);
  let triggerEl: HTMLButtonElement | undefined = $state();
  let menuEl: HTMLDivElement | undefined = $state();
  let searchEl: HTMLInputElement | undefined = $state();
  let listEl: HTMLUListElement | undefined = $state();
  let menuPos = $state({ left: 8, top: 40, width: 280, maxHeight: 300 });

  const allOptions = $derived(buildPeriodOptions(years, seasons));
  const searching = $derived(query.trim().length > 0);
  const shown = $derived(filterPeriodOptions(allOptions, query));

  const selectedOption = $derived.by<PeriodOption>(() => {
    const found = allOptions.find((o) => periodsEqual(o.value, value));
    if (found) return found;
    if (value.kind === "year") {
      return {
        key: periodKey(value),
        value,
        section: "years",
        label: value.year,
        ancestors: [],
        depth: 0,
        seasonKind: null,
        colour: null,
        from: `${value.year}-01-01`,
        to: `${value.year}-12-31`,
        searchText: value.year,
      };
    }
    return allOptions[0];
  });

  function updatePosition() {
    if (!triggerEl) return;
    const r = triggerEl.getBoundingClientRect();
    const vw = window.innerWidth || 1024;
    const vh = window.innerHeight || 768;
    const width = Math.min(Math.max(r.width, 280), Math.max(200, vw - 16));
    const left = Math.max(8, Math.min(r.left, vw - width - 8));
    const spaceBelow = vh - r.bottom - 10;
    const maxHeight = Math.max(160, Math.min(340, spaceBelow - 44));
    menuPos = { left, top: r.bottom + 2, width, maxHeight };
  }

  async function openMenu(initialQuery = "") {
    query = initialQuery;
    updatePosition();
    open = true;
    await tick();
    if (initialQuery) {
      activeIndex = 0;
    } else {
      const idx = shown.findIndex((o) => periodsEqual(o.value, value));
      activeIndex = idx >= 0 ? idx : 0;
    }
    searchEl?.focus();
    scrollActiveIntoView();
  }

  function closeMenu(refocus = false) {
    if (!open) return;
    open = false;
    query = "";
    if (refocus) triggerEl?.focus();
  }

  function pick(opt: PeriodOption) {
    open = false;
    query = "";
    onselect(opt.value);
    triggerEl?.focus();
  }

  function scrollActiveIntoView() {
    void tick().then(() => {
      const el = listEl?.querySelector<HTMLElement>(`li[data-option-index="${activeIndex}"]`);
      el?.scrollIntoView?.({ block: "nearest" });
    });
  }

  function onTriggerKeydown(e: KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      void openMenu();
    } else if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey && e.key !== " ") {
      // Allow starting to type immediately when the selector is focused.
      e.preventDefault();
      void openMenu(e.key);
    }
  }

  function onSearchKeydown(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (shown.length > 0) {
        activeIndex = (activeIndex + 1) % shown.length;
        scrollActiveIntoView();
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (shown.length > 0) {
        activeIndex = (activeIndex - 1 + shown.length) % shown.length;
        scrollActiveIntoView();
      }
    } else if (e.key === "Home") {
      if (shown.length > 0) {
        e.preventDefault();
        activeIndex = 0;
        scrollActiveIntoView();
      }
    } else if (e.key === "End") {
      if (shown.length > 0) {
        e.preventDefault();
        activeIndex = shown.length - 1;
        scrollActiveIntoView();
      }
    } else if (e.key === "Enter") {
      e.preventDefault();
      const target = shown[activeIndex] ?? shown[0];
      if (target) pick(target);
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closeMenu(true);
    }
  }

  // Keep highlight valid when search results shrink or change.
  $effect(() => {
    void query;
    if (open) activeIndex = 0;
  });

  // Close when clicking outside the trigger or popover, or resizing the window.
  $effect(() => {
    if (!open) return;
    const onPointerDown = (e: PointerEvent) => {
      const t = e.target as Node | null;
      if (!t) return;
      if (triggerEl?.contains(t) || menuEl?.contains(t)) return;
      closeMenu(false);
    };
    const onResize = () => updatePosition();
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("resize", onResize);
    };
  });
</script>

<button
  type="button"
  class="period-trigger"
  bind:this={triggerEl}
  aria-label="Filter by year, season, block, or phase"
  aria-haspopup="listbox"
  aria-expanded={open}
  title={periodOptionTitle(selectedOption)}
  onclick={() => (open ? closeMenu(false) : void openMenu())}
  onkeydown={onTriggerKeydown}
>
  {#if selectedOption.colour}
    <span class="swatch" style:background={selectedOption.colour}></span>
  {/if}
  <span class="trigger-label">{selectedOption.label}</span>
  <span class="caret" aria-hidden="true">▾</span>
</button>

{#if open}
  <div
    class="period-menu"
    bind:this={menuEl}
    style:left="{menuPos.left}px"
    style:top="{menuPos.top}px"
    style:width="{menuPos.width}px"
    use:escapeClose={() => closeMenu(true)}
  >
    <div class="search-wrap">
      <input
        type="search"
        bind:this={searchEl}
        bind:value={query}
        placeholder="Search years, seasons, blocks, phases…"
        aria-label="Search years, seasons, blocks, or phases"
        onkeydown={onSearchKeydown}
      />
    </div>
    <ul
      role="listbox"
      aria-label="Period options"
      bind:this={listEl}
      style:max-height="{menuPos.maxHeight}px"
    >
      {#each shown as opt, i (opt.key)}
        {@const prev = i > 0 ? shown[i - 1] : null}
        {#if !searching && opt.section === "years" && prev?.section !== "years"}
          <li class="section-head" role="presentation">Years</li>
        {:else if !searching && opt.section === "seasons" && prev?.section !== "seasons"}
          <li class="section-head" role="presentation">Seasons, blocks &amp; phases</li>
        {/if}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <li
          role="option"
          data-option-key={opt.key}
          data-option-index={i}
          aria-selected={periodsEqual(opt.value, value)}
          class="option"
          class:active={i === activeIndex}
          class:selected={periodsEqual(opt.value, value)}
          style:padding-left={!searching && opt.depth > 0 ? `${8 + opt.depth * 14}px` : undefined}
          title={periodOptionTitle(opt)}
          onmouseenter={() => (activeIndex = i)}
          onclick={() => pick(opt)}
        >
          {#if !searching && opt.depth > 0}
            <span class="branch" aria-hidden="true">└</span>
          {/if}
          {#if opt.colour}
            <span class="swatch" style:background={opt.colour}></span>
          {/if}
          <span class="opt-body">
            <span class="opt-main">
              <span class="opt-label">{opt.label}</span>
              {#if opt.seasonKind && (searching || opt.seasonKind !== "season")}
                <span class="opt-kind">{opt.seasonKind}</span>
              {/if}
            </span>
            {#if searching && (opt.ancestors.length > 0 || (opt.section === "seasons" && opt.from && opt.to))}
              <span class="opt-sub">
                {#if opt.ancestors.length > 0}{opt.ancestors.join(" › ")}{/if}
                {#if opt.ancestors.length > 0 && opt.from && opt.to} · {/if}
                {#if opt.from && opt.to}{opt.from} – {opt.to}{/if}
              </span>
            {:else if !searching && opt.section === "seasons" && opt.from && opt.to}
              <span class="opt-dates">{opt.from} – {opt.to}</span>
            {/if}
          </span>
        </li>
      {:else}
        <li class="empty muted" role="presentation">No matching periods.</li>
      {/each}
    </ul>
  </div>
{/if}

<style>
  .period-trigger {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 5px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 3px 6px;
    text-align: left;
    line-height: 1.4;
  }
  .period-trigger:hover {
    border-color: var(--accent);
  }
  .trigger-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .caret {
    flex: none;
    color: var(--muted);
    font-size: calc(10px * var(--font-scale, 1));
  }
  .period-menu {
    position: fixed;
    z-index: 150;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.22);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .search-wrap {
    padding: 6px;
    border-bottom: 1px solid var(--border);
  }
  .search-wrap input {
    width: 100%;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 4px 0;
    overflow: auto;
  }
  .section-head {
    padding: 5px 8px 2px;
    font-size: calc(11px * var(--font-scale, 1));
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
    user-select: none;
  }
  .option {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 4px 8px;
    cursor: pointer;
  }
  .option.active {
    background: var(--selection);
  }
  .option.selected .opt-label {
    font-weight: 600;
  }
  .branch {
    color: var(--muted);
    font-size: calc(11px * var(--font-scale, 1));
    line-height: 1.4;
    flex: none;
  }
  .swatch {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    flex: none;
    margin-top: 5px;
  }
  .period-trigger .swatch {
    margin-top: 0;
  }
  .opt-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .opt-main {
    display: flex;
    align-items: baseline;
    gap: 5px;
    min-width: 0;
  }
  .opt-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .opt-kind {
    flex: none;
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--muted);
  }
  .opt-sub,
  .opt-dates {
    font-size: calc(11px * var(--font-scale, 1));
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .empty {
    padding: 8px 10px;
    cursor: default;
  }
</style>
