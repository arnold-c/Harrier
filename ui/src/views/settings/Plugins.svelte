<script lang="ts">
  // Chart plugins: install from a folder (after showing the manifest),
  // enable, disable, uninstall.
  import { api, errorMessage } from "../../api/client";
  import type { PluginManifest, PluginRecord } from "../../api/client";
  import { askConfirm } from "../../lib/ask";
  import { pickFolder } from "../../lib/dialog";
  import { escapeClose } from "../../lib/escape";
  import { loadPlugins } from "../../plugins/host";

  let plugins = $state<PluginRecord[]>([]);
  let pending = $state<{ folder: string; manifest: PluginManifest } | null>(null);
  let failures = $state<Record<string, string>>({});
  let error = $state<string | null>(null);

  async function refresh() {
    try {
      plugins = await api.pluginsList();
      failures = await loadPlugins();
      error = null;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  $effect(() => {
    refresh();
  });

  async function choose() {
    const folder = await pickFolder("Choose a plugin folder (with manifest.json)");
    if (!folder) return;
    try {
      pending = { folder, manifest: await api.pluginsReadManifest(folder) };
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function install() {
    if (!pending) return;
    try {
      await api.pluginsInstall(pending.folder);
      pending = null;
      await refresh();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<section>
  <div class="row"><h3 class="grow">Chart plugins</h3><button onclick={choose}>Install from folder…</button></div>
  <p class="muted">Plugins run in a sandbox with no network or file access. They can only read data through the same requests built-in charts use.</p>
  {#if error}<p class="error">{error}</p>{/if}
  <table>
    <tbody>
      {#each plugins as p (p.manifest.id)}
        <tr>
          <td><b>{p.manifest.name}</b> <span class="muted">{p.manifest.id} {p.manifest.version}</span></td>
          <td class="muted">{(p.manifest.requests ?? []).join(", ")}</td>
          <td>
            <label><input type="checkbox" checked={p.enabled} onchange={async (e) => { await api.pluginsSetEnabled(p.manifest.id, (e.target as HTMLInputElement).checked); refresh(); }} /> enabled</label>
          </td>
          <td><button class="danger" onclick={async () => { if (await askConfirm(`Uninstall ${p.manifest.name}?`, { action: "Uninstall", danger: true })) { await api.pluginsUninstall(p.manifest.id); refresh(); } }}>Uninstall</button></td>
        </tr>
        {#if failures[p.manifest.id]}<tr><td colspan="4" class="error">{failures[p.manifest.id]}</td></tr>{/if}
      {:else}
        <tr><td class="muted">No plugins installed. See examples/plugins for a starting point.</td></tr>
      {/each}
    </tbody>
  </table>
</section>

{#if pending}
  <div class="modal-backdrop" use:escapeClose={() => (pending = null)}>
    <div class="modal">
      <h3>Install {pending.manifest.name}?</h3>
      <p><b>{pending.manifest.id}</b> version {pending.manifest.version}, for {pending.manifest.scope} pages.</p>
      {#if pending.manifest.description}<p>{pending.manifest.description}</p>{/if}
      <p>It will be able to read: {(pending.manifest.requests ?? []).join(", ") || "nothing"}.</p>
      <div class="row"><span class="grow"></span><button onclick={() => (pending = null)}>Cancel</button><button class="primary" onclick={install}>Install</button></div>
    </div>
  </div>
{/if}
