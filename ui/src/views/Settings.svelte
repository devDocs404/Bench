<script lang="ts">
  import { appDataDir } from "@tauri-apps/api/path";
  import { api } from "../lib/api";
  import { ago } from "../lib/format";
  import { loadPandora, pandora, syncPandora, toast } from "../lib/stores.svelte";
  import Icon from "../lib/ui/Icon.svelte";
  import { checkForUpdate, installUpdate, updater } from "../lib/updater.svelte";

  let url = $state(pandora.config?.url ?? "");
  let token = $state("");
  let saving = $state(false);
  let dataDir = $state("");
  appDataDir().then((d) => (dataDir = d));

  $effect(() => {
    if (pandora.config && !url) url = pandora.config.url;
  });

  const hasToken = $derived(pandora.config?.hasToken ?? false);
  const canSave = $derived(url.trim().length > 0 && (hasToken || token.trim().length > 0));

  async function saveAndSync() {
    saving = true;
    try {
      await api.pandoraSaveConfig(url.trim(), token.trim() ? token.trim() : null);
      token = "";
      await loadPandora();
      await syncPandora();
    } catch (e) {
      toast(String(e), "error");
    } finally {
      saving = false;
    }
  }

  const shortcuts: [string, string][] = [
    ["Ctrl K", "Search everything / run an action"],
    ["Ctrl 1  ·  Ctrl 2", "Prints  ·  Inventory"],
    ["Alt ←  ·  Alt →", "Back  ·  Forward (mouse side buttons too)"],
    ["Ctrl N", "New print project"],
    ["Ctrl O", "Import STL or CAD files (in a project)"],
    ["1 · 2 · 3", "Models · BOM · Cost tabs (in a project)"],
    ["↑ ↓", "Move through models or parts"],
    ["Ctrl F", "Filter the current list"],
    ["Ctrl A", "Select all models"],
    ["Delete", "Remove selected models from the project (files stay on disk)"],
    ["F5", "Re-check files: missing or changed → re-analyse"],
    ["Esc", "Close panel / clear selection"],
    ["Ctrl ,", "Settings"],
  ];
</script>

<div class="page fade-in">
  <h1>Settings</h1>

  <section class="panel card">
    <div class="card-head">
      <div class="icon-box"><Icon name="database" size={18} /></div>
      <div class="grow">
        <h2>Pandora inventory</h2>
        <p class="muted">Connection to the Turso database behind Pandora. Bench reads parts and stock, and writes only BOMs (projects and their lines). Stock counts are never changed.</p>
      </div>
      {#if pandora.snapshot}
        <span class="badge ok"><span class="dot"></span>Synced {ago(pandora.snapshot.syncedAt)}</span>
      {:else if hasToken}
        <span class="badge">Not synced</span>
      {:else}
        <span class="badge">Not connected</span>
      {/if}
    </div>

    <div class="form">
      <label>
        <span>Database URL</span>
        <input bind:value={url} placeholder="libsql://pandora-yourname.turso.io" spellcheck="false" />
      </label>
      <label>
        <span>Database token {#if hasToken}<i class="faint">(saved. Leave empty to keep it.)</i>{/if}</span>
        <input type="password" bind:value={token} placeholder={hasToken ? "••••••••••••••••" : "Paste token"} autocomplete="off" />
      </label>
      <div class="row">
        <button class="primary" onclick={saveAndSync} disabled={!canSave || saving || pandora.syncing}>
          <Icon name="refresh" size={14} /> {saving || pandora.syncing ? "Connecting…" : "Save & sync"}
        </button>
        {#if pandora.error}<span class="err">{pandora.error}</span>{/if}
        {#if pandora.snapshot && !pandora.error}
          <span class="muted">{pandora.snapshot.parts.length} parts · {pandora.snapshot.projects.length} BOMs</span>
        {/if}
      </div>
      <details>
        <summary class="muted">How do I get these?</summary>
        <ol class="muted">
          <li>Database URL: <code>turso db show &lt;db-name&gt; --url</code> (the same value as Pandora's <code>DATABASE_URL</code>).</li>
          <li>Token: <code>turso db tokens create &lt;db-name&gt;</code> (a <code>--read-only</code> token works too, but then BOMs can only be viewed)</li>
        </ol>
        <p class="note">The token is stored only in Bench's local database on this PC. It is sent only to your Turso URL and never shown again.</p>
      </details>
    </div>
  </section>

  <section class="panel card">
    <div class="card-head">
      <div class="icon-box"><Icon name="folder" size={18} /></div>
      <div class="grow">
        <h2>Data</h2>
        <p class="muted">Projects, materials, the geometry cache and an automatic backup (taken at every launch). Everything stays on this PC.</p>
      </div>
      <button class="sm" onclick={() => api.openDataDir().catch((e) => toast(String(e), "error"))} disabled={!dataDir}><Icon name="external" size={13} /> Open folder</button>
    </div>
    <code class="path">{dataDir}</code>
  </section>

  <section class="panel card">
    <div class="card-head">
      <div class="icon-box"><Icon name="refresh" size={18} /></div>
      <div class="grow">
        <h2>Updates</h2>
        <p class="muted">
          Bench {updater.current ? `v${updater.current}` : ""}.
          {#if updater.phase === "checking"}Checking…
          {:else if updater.phase === "none"}You're on the latest version.
          {:else if updater.phase === "available"}Version {updater.version} is available.
          {:else if updater.phase === "downloading"}Downloading v{updater.version}… {Math.round(updater.progress * 100)}%
          {:else if updater.phase === "installing"}Installing, Bench will restart…
          {:else if updater.phase === "error"}<span class="err-text">Couldn't check: {updater.error}</span>
          {:else}Checked automatically when Bench starts.{/if}
        </p>
      </div>
      {#if updater.phase === "available"}
        <button class="sm primary" onclick={installUpdate}><Icon name="upload" size={13} /> Install v{updater.version}</button>
      {:else}
        <button class="sm" onclick={() => checkForUpdate()} disabled={updater.phase === "checking" || updater.phase === "downloading" || updater.phase === "installing"}>Check for updates</button>
      {/if}
    </div>
  </section>

  <section class="panel card">
    <div class="card-head">
      <div class="icon-box"><Icon name="command" size={18} /></div>
      <h2 class="grow">Keyboard</h2>
    </div>
    <div class="keys">
      {#each shortcuts as [k, d]}
        <span class="k">{#each k.split("  ·  ") as part, i}{#if i}<span class="faint"> · </span>{/if}<kbd>{part}</kbd>{/each}</span>
        <span class="muted">{d}</span>
      {/each}
    </div>
  </section>

  <p class="note">Bench 0.2 · offline-first · all amounts in ₹</p>
</div>

<style>
  .err-text {
    color: var(--danger);
  }
  .page {
    height: 100%;
    overflow: auto;
    padding: 24px;
    display: grid;
    gap: 16px;
    align-content: start;
    max-width: 760px;
  }
  .card {
    padding: 18px;
    display: grid;
    gap: 16px;
  }
  .card-head {
    display: flex;
    gap: 14px;
    align-items: flex-start;
  }
  .card-head p {
    margin: 3px 0 0;
  }
  .icon-box {
    width: 36px;
    height: 36px;
    border-radius: 9px;
    display: grid;
    place-items: center;
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  .form {
    display: grid;
    gap: 12px;
  }
  label {
    display: grid;
    gap: 6px;
  }
  label span {
    font-size: 12px;
    color: var(--body);
  }
  label i {
    font-style: normal;
  }
  input {
    font-family: var(--mono);
    font-size: 12.5px;
  }
  .err {
    color: var(--danger);
  }
  details summary {
    cursor: pointer;
    font-size: 12.5px;
  }
  ol {
    margin: 8px 0;
    padding-left: 20px;
    line-height: 1.8;
    font-size: 12.5px;
  }
  code {
    font-family: var(--mono);
    font-size: 12px;
    background: var(--surface-2);
    padding: 1px 5px;
    border-radius: 4px;
    color: var(--ink);
  }
  .path {
    display: block;
    padding: 8px 10px;
    color: var(--body);
    word-break: break-all;
  }
  .keys {
    display: grid;
    grid-template-columns: 170px minmax(0, 1fr);
    gap: 8px 16px;
    align-items: center;
  }
</style>
