<script lang="ts">
  // Background job progress, import summaries and the duplicate prompt.
  // The toasts sit above every view and dialog, Settings included, so
  // progress and messages show wherever they were started from. On
  // opening, they also say when backups can't run, or the last one (such
  // as the one when this library was last closed) failed.
  import { onMount } from "svelte";
  import { api, inTauri, onJobProgress, servedByServer } from "../api/client";
  import type { ImportReport, JobProgress } from "../api/client";
  import { notices, tell } from "../lib/ask";
  import { escapeClose } from "../lib/escape";
  import { bumpData } from "../state/context";
  import { autoImportNews, importError, importPaths, needsDecision, nothingNewDetail, summarise } from "./import";
  import { openReview, reviewLoading } from "./review";

  let running = $state<Record<number, JobProgress>>({});
  let messages = $state<{ id: number; text: string; error: boolean }[]>([]);
  let pending = $state<ImportReport[]>([]);

  function note(text: string, error = false) {
    const id = Date.now() + Math.random();
    messages = [...messages, { id, text, error }];
    setTimeout(() => (messages = messages.filter((m) => m.id !== id)), error ? 12000 : 6000);
  }

  onMount(() => {
    const unlisten = onJobProgress((p) => {
      if (!p.finished) {
        running = { ...running, [p.job_id]: p };
        return;
      }
      const { [p.job_id]: _, ...rest } = running;
      running = rest;
      bumpData();
      if (p.error) note(`${p.label} failed: ${p.error}`, true);
      else if (p.label === "Backup") note(`Saved the backup${servedByServer() ? " on the server" : ""} to ${p.detail}.`);
      else if (p.label === "Re-read") note("Read again from the original files.");
      else if (p.label === "Folder scan" && !autoImportNews(p.reports)) {
        tell("No new files to import", nothingNewDetail(p.reports));
      } else if (p.label === "Duplicate scan" && p.reports.length === 0) {
        tell("No duplicates found", "No library activity was recorded at the same time as another, or carries straight on from one.");
      } else if (
        p.label === "Duplicate scan" ||
        p.label === "Import" ||
        p.label === "GoldenCheetah import" ||
        ((p.label === "Auto-import" || p.label === "Folder scan" || p.label === "Garmin Connect") &&
          autoImportNews(p.reports))
      ) {
        note(summarise(p.reports));
        for (const r of p.reports.filter((r) => r.outcome.status === "failed")) {
          note(`${r.path}: ${r.outcome.status === "failed" ? r.outcome.error : ""}`, true);
        }
        pending = [...pending, ...needsDecision(p.reports)];
        if (p.reports.some((r) => r.outcome.status === "staged")) openReview().catch(() => {});
      }
    });
    void warnOfBackups();
    const unsub = importError.subscribe((e) => e && note(e, true));
    const unNotices = notices.subscribe((n) => {
      if (n.length === 0) return;
      n.forEach((text) => note(text));
      notices.set([]);
    });
    return () => {
      unlisten.then((f) => f());
      unsub();
      unNotices();
    };
  });

  /** Says, once on opening, why backups can't run, or else that the last one failed. */
  async function warnOfBackups() {
    if (!inTauri()) return;
    try {
      const { problem, last } = await api.backupStatus();
      if (problem) note(`Backups: ${problem}`, true);
      else if (last?.error) {
        const when = new Date(last.at).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
        note(`The last backup, ${when}, failed: ${last.error}`, true);
      }
    } catch {
      // No library open: nothing to warn of.
    }
  }

  async function decide(report: ImportReport, policy: "skip" | "replace" | "merge" | "keep") {
    pending = pending.filter((r) => r !== report);
    if (policy !== "skip") await importPaths([report.path], policy);
  }
</script>

<div class="jobs">
  {#each Object.values(running) as job (job.job_id)}
    <div class="toast">
      {job.label}… {job.total > 0 ? `${job.done}/${job.total}` : ""}
      {#if job.total > 0}
        <progress max={job.total} value={job.done}></progress>
      {:else}
        <progress></progress>
      {/if}
    </div>
  {/each}
  {#if $reviewLoading}
    <div class="toast">
      Preparing merge review…
      <progress></progress>
    </div>
  {/if}
  {#each messages as m (m.id)}
    <div class="toast" class:error={m.error}>{m.text}</div>
  {/each}
</div>

{#if pending.length > 0}
  <div class="modal-backdrop" use:escapeClose={() => (pending = [])}>
    <div class="modal">
      <h3>Possible duplicates</h3>
      <p class="muted">
        These look like activities you already have: same sport, a start within a minute, and a similar duration.
      </p>
      {#each pending as r (r.path + r.index)}
        <div class="row dup">
          <span class="grow" title={r.path}>{r.path.split(/[\\/]/).pop()}</span>
          <button onclick={() => decide(r, "skip")}>Skip</button>
          <button onclick={() => decide(r, "replace")}>Replace</button>
          <button onclick={() => decide(r, "merge")} title="Keep the existing activity and add channels it lacks">
            Merge
          </button>
          <button onclick={() => decide(r, "keep")}>Keep both</button>
        </div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .jobs {
    position: fixed;
    right: 12px;
    bottom: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    /* Above Settings (90), modals (100) and asks (110). */
    z-index: 120;
    /* The column lets clicks through to what is beside the toasts. */
    pointer-events: none;
  }
  .toast {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 6px 10px;
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.15);
    max-width: 420px;
    overflow-wrap: anywhere;
    pointer-events: auto;
  }
  .toast.error {
    border-color: var(--danger);
  }
  progress {
    width: 100%;
  }
  .dup {
    padding: 4px 0;
  }
</style>
