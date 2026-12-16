<script lang="ts">
  import { loadQuoteDefaults } from "./lib/quote.svelte";
  import { onMount } from "svelte";
  import { ago } from "./lib/format";
  import {
    back,
    forward,
    go,
    isPandoraConnected,
    loadMaterials,
    loadPandora,
    nav,
    palette,
    pandora,
    sectionOf,
    syncPandora,
    type Route,
  } from "./lib/stores.svelte";
  import { checkForUpdate, installUpdate, updater } from "./lib/updater.svelte";
  import CommandPalette from "./lib/ui/CommandPalette.svelte";
  import Icon from "./lib/ui/Icon.svelte";
  import Overlays from "./lib/ui/Overlays.svelte";
  import Projects from "./views/prints/Projects.svelte";
  import Materials from "./views/prints/Materials.svelte";
  import Project from "./views/project/Project.svelte";
  import Parts from "./views/inventory/Parts.svelte";
  import Boms from "./views/inventory/Boms.svelte";
  import Settings from "./views/Settings.svelte";

  const route = $derived(nav.route);
  const section = $derived(sectionOf(route));
  const lowCount = $derived(pandora.snapshot?.parts.filter((p) => p.lowStock).length ?? 0);

  // Re-render "synced 2 min ago" once a minute.
  let now = $state(Date.now());
  onMount(() => {
    loadMaterials();
    loadQuoteDefaults();
    // Quiet update check a few seconds after start-up (silent when offline).
    setTimeout(() => checkForUpdate({ quiet: true }), 4000);
    loadPandora().then(() => {
      if (isPandoraConnected()) syncPandora({ quiet: true });
    });
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  type Tab = { label: string; route: Route; active: boolean; count?: number; warn?: boolean };
  const tabs = $derived.by<Tab[]>(() => {
    if (section === "prints")
      return [
        { label: "Projects", route: { view: "projects" }, active: route.view === "projects" || route.view === "project" },
        { label: "Materials & rates", route: { view: "materials" }, active: route.view === "materials" },
      ];
    if (section === "inventory")
      return [
        { label: "Parts", route: { view: "parts" }, active: route.view === "parts" && route.filter !== "low", count: pandora.snapshot?.parts.length },
        { label: "BOMs", route: { view: "boms" }, active: route.view === "boms", count: pandora.snapshot?.projects.length },
        { label: "Low stock", route: { view: "parts", filter: "low" }, active: route.view === "parts" && route.filter === "low", count: lowCount, warn: lowCount > 0 },
      ];
    return [];
  });

  function onKey(e: KeyboardEvent) {
    const k = e.key.toLowerCase();
    if (e.altKey && !e.ctrlKey && !e.shiftKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      e.preventDefault();
      if (e.key === "ArrowLeft") back();
      else forward();
    } else if (e.ctrlKey && k === "k") {
      e.preventDefault();
      palette.open = !palette.open;
    } else if (e.ctrlKey && k === "1") {
      e.preventDefault();
      go({ view: "projects" });
    } else if (e.ctrlKey && k === "2") {
      e.preventDefault();
      go({ view: "parts" });
    } else if (e.ctrlKey && k === ",") {
      e.preventDefault();
      go({ view: "settings" });
    }
  }
</script>

<!-- Mouse side buttons: 3 = back, 4 = forward. mousedown is suppressed so
     WebView2 doesn't also run its own (empty) history navigation. -->
<svelte:window
  onkeydown={onKey}
  onmousedown={(e) => (e.button === 3 || e.button === 4) && e.preventDefault()}
  onmouseup={(e) => {
    if (e.button === 3) (e.preventDefault(), back());
    else if (e.button === 4) (e.preventDefault(), forward());
  }}
/>

<div class="shell">
  <header class="topbar">
    <div class="history">
      <button class="icon ghost sm" onclick={back} disabled={!nav.back.length} title="Back (Alt+←)" aria-label="Back"
        ><Icon name="chevronLeft" size={16} /></button
      >
      <button class="icon ghost sm" onclick={forward} disabled={!nav.forward.length} title="Forward (Alt+→)" aria-label="Forward"
        ><Icon name="chevronRight" size={16} /></button
      >
    </div>

    <button class="brand ghost" onclick={() => go({ view: "projects" })} aria-label="Bench home">
      <svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true">
        <rect x="1.5" y="1.5" width="21" height="21" rx="5" fill="#5D459B" />
        <polygon points="12,10 17.5,13 12,16 6.5,13" fill="#F6F1E6" />
        <polygon points="6.5,13 12,16 12,20.5 6.5,17.5" fill="#F6F1E6" />
        <polygon points="17.5,13 12,16 12,20.5 17.5,17.5" fill="#E4DCC8" />
        <rect x="9.5" y="4" width="5" height="2.4" rx="0.8" fill="#F5B32E" />
        <polygon points="10.2,6.4 13.8,6.4 12.6,8.6 11.4,8.6" fill="#F5B32E" />
      </svg>
      <span>Bench</span>
    </button>

    <nav class="primary" aria-label="Sections">
      <button class:on={section === "prints"} class:ink-tab-h={section === "prints"} onclick={() => go({ view: "projects" })}>
        <Icon name="box" size={15} /> Prints
      </button>
      <button class:on={section === "inventory"} class:ink-tab-h={section === "inventory"} onclick={() => go({ view: "parts" })}>
        <Icon name="cpu" size={15} /> Inventory
        {#if lowCount > 0}<span class="pip" title="{lowCount} low-stock parts"></span>{/if}
      </button>
    </nav>

    <div class="grow"></div>

    {#if updater.phase === "available" && !updater.dismissed}
      <span class="update">
        <button class="sm primary" onclick={installUpdate} title={updater.notes ?? ""}>
          <Icon name="upload" size={13} /> Update to v{updater.version}
        </button>
        <button class="sm icon ghost" onclick={() => (updater.dismissed = true)} title="Later" aria-label="Dismiss update"><Icon name="x" size={13} /></button>
      </span>
    {:else if updater.phase === "downloading" || updater.phase === "installing"}
      <span class="update muted">
        {updater.phase === "installing" ? "Installing…" : `Downloading update ${Math.round(updater.progress * 100)}%`}
      </span>
    {/if}

    <button class="search-btn" onclick={() => (palette.open = true)}>
      <Icon name="search" size={14} />
      <span>Search</span>
      <kbd>Ctrl K</kbd>
    </button>

    {#if isPandoraConnected()}
      <button
        class="sync ghost"
        class:err={pandora.error}
        onclick={() => syncPandora()}
        title={pandora.error ?? "Sync Pandora inventory"}
      >
        <span class="spin" class:on={pandora.syncing}><Icon name="refresh" size={14} /></span>
        {#if pandora.syncing}Syncing…
        {:else if pandora.error}Sync failed
        {:else if pandora.snapshot}{now && ago(pandora.snapshot.syncedAt)}
        {:else}Sync{/if}
      </button>
    {:else}
      <button class="ghost" onclick={() => go({ view: "settings" })}>
        <Icon name="link" size={14} /> Connect Pandora
      </button>
    {/if}

    <button
      class="icon ghost"
      class:active={section === "settings"}
      onclick={() => go({ view: "settings" })}
      title="Settings (Ctrl+,)"
      aria-label="Settings"><Icon name="settings" /></button
    >
  </header>

  {#if tabs.length && route.view !== "project"}
    <nav class="subbar" aria-label="Pages">
      {#each tabs as t}
        <button class:on={t.active} class:ink-tab-h={t.active} onclick={() => go(t.route)}>
          {t.label}
          {#if t.count != null}<span class="count" class:warn={t.warn}>{t.count}</span>{/if}
        </button>
      {/each}
    </nav>
  {/if}

  <main>
    {#if route.view === "projects"}
      <Projects />
    {:else if route.view === "materials"}
      <Materials />
    {:else if route.view === "project"}
      {#key route.id}
        <Project id={route.id} tab={route.tab} />
      {/key}
    {:else if route.view === "parts"}
      <Parts filter={route.filter} partId={route.partId} />
    {:else if route.view === "boms"}
      <Boms id={route.id} />
    {:else}
      <Settings />
    {/if}
  </main>
</div>

<CommandPalette />
<Overlays />

<style>
  .shell {
    height: 100%;
    display: grid;
    grid-template-rows: auto auto 1fr;
  }
  .topbar {
    height: 52px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg);
  }
  .history {
    display: flex;
    gap: 0;
    margin-right: 4px;
  }
  .history button:disabled {
    opacity: 0.3;
    background: transparent;
  }
  .brand {
    gap: 8px;
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--ink);
    padding: 0 10px 0 6px;
    margin-right: 10px;
  }
  .primary {
    display: flex;
    gap: 2px;
  }
  .primary button {
    position: relative;
    border-color: transparent;
    background: transparent;
    color: var(--body);
  }
  .primary button:hover {
    color: var(--ink);
    background: var(--surface-2);
    border-color: transparent;
  }
  .primary button.on {
    color: var(--ink);
    background: var(--surface-2);
  }
  .pip {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
  .update {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    margin-right: 6px;
    font-size: 12.5px;
  }
  .search-btn {
    width: 240px;
    justify-content: flex-start;
    color: var(--faint);
    font-weight: 400;
    background: var(--surface);
  }
  .search-btn kbd {
    margin-left: auto;
  }
  .sync {
    font-weight: 400;
    font-size: 12.5px;
    min-width: 0;
  }
  .sync.err {
    color: var(--danger);
  }
  .spin {
    display: inline-flex;
  }
  .spin.on {
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .icon.active {
    color: var(--ink);
    background: var(--surface-2);
  }
  .subbar {
    height: 44px;
    display: flex;
    align-items: flex-end;
    gap: 4px;
    padding: 0 16px;
    border-bottom: 1px solid var(--border);
  }
  .subbar button {
    height: 44px;
    border: none;
    border-radius: 0;
    background: transparent;
    color: var(--body);
    padding: 0 10px;
    box-shadow: inset 0 -2px 0 transparent;
  }
  .subbar button:hover {
    color: var(--ink);
    background: transparent;
  }
  .subbar button.on {
    color: var(--ink);
  }
  .count {
    font-family: var(--mono);
    font-size: 11px;
    padding: 0 6px;
    border-radius: 10px;
    background: var(--surface-2);
    color: var(--body);
  }
  .count.warn {
    background: var(--warn-soft);
    color: var(--warn);
  }
  main {
    /* Always the stretching row, even on pages without the sub-tab bar. */
    grid-row: 3;
    min-height: 0;
    min-width: 0;
    overflow: hidden;
  }
</style>
