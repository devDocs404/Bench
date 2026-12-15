<script lang="ts">
  import { api, type ProjectOverview } from "../../lib/api";
  import { computeBom } from "../../lib/bom";
  import { ago, grams, matches, money } from "../../lib/format";
  import { confirmDialog, go, pandora, promptDialog, toast } from "../../lib/stores.svelte";
  import Icon from "../../lib/ui/Icon.svelte";

  let items = $state<ProjectOverview[] | null>(null);
  let showArchived = $state(false);
  let query = $state("");
  let menuFor = $state<number | null>(null);
  let searchEl = $state<HTMLInputElement>();

  const load = async () => (items = await api.projectOverviews(showArchived));
  $effect(() => {
    showArchived;
    load();
  });

  const bomFor = (o: ProjectOverview) => {
    const pp = pandora.snapshot?.projects.find((p) => p.id === o.project.pandoraProjectId);
    return pp && pandora.snapshot ? { project: pp, bom: computeBom(pp, pandora.snapshot) } : null;
  };

  const filtered = $derived((items ?? []).filter((o) => matches(`${o.project.name} ${o.project.description}`, query)));
  const templates = $derived(filtered.filter((o) => o.project.isTemplate));
  const projects = $derived(filtered.filter((o) => !o.project.isTemplate));
  const grand = $derived(
    projects.reduce(
      (a, o) => {
        const b = bomFor(o);
        return { weight: a.weight + o.totals.weightG, prints: a.prints + o.totals.supplierCost, bom: a.bom + (b?.bom.cost ?? 0) };
      },
      { weight: 0, prints: 0, bom: 0 },
    ),
  );

  async function create() {
    const name = await promptDialog({ title: "New print project", placeholder: "e.g. Sensor hub enclosure", confirmLabel: "Create" });
    if (!name) return;
    const p = await api.createProject(name);
    go({ view: "project", id: p.id, tab: "models" });
  }

  async function duplicate(o: ProjectOverview) {
    menuFor = null;
    const name = await promptDialog({ title: "Duplicate project", value: `${o.project.name} (copy)`, confirmLabel: "Duplicate" });
    if (!name) return;
    const p = await api.duplicateProject(o.project.id, name, false);
    toast(`Created “${p.name}”`, "ok");
    load();
  }

  async function saveAsTemplate(o: ProjectOverview) {
    menuFor = null;
    const name = await promptDialog({ title: "Save as template", value: o.project.name, confirmLabel: "Save template" });
    if (!name) return;
    await api.duplicateProject(o.project.id, name, true);
    toast(`Saved template “${name}”. Your project is unchanged.`, "ok");
    load();
  }

  /** New project from a template: a full copy, then opened. */
  async function useTemplate(o: ProjectOverview) {
    menuFor = null;
    const name = await promptDialog({ title: `New project from “${o.project.name}”`, placeholder: "Project name", confirmLabel: "Create" });
    if (!name) return;
    const p = await api.duplicateProject(o.project.id, name, false);
    go({ view: "project", id: p.id, tab: "models" });
  }

  const open = (o: ProjectOverview) =>
    o.project.isTemplate ? useTemplate(o) : go({ view: "project", id: o.project.id, tab: "models" });

  async function rename(o: ProjectOverview) {
    menuFor = null;
    const name = await promptDialog({ title: "Rename project", value: o.project.name, confirmLabel: "Rename" });
    if (!name) return;
    await api.updateProject({ ...o.project, name });
    load();
  }

  async function toggleArchive(o: ProjectOverview) {
    menuFor = null;
    await api.updateProject({ ...o.project, archived: !o.project.archived });
    toast(o.project.archived ? `Restored “${o.project.name}”` : `Archived “${o.project.name}”`, "ok");
    load();
  }

  async function remove(o: ProjectOverview) {
    menuFor = null;
    const ok = await confirmDialog({
      title: `Delete “${o.project.name}”?`,
      message: "Removes the project and its file list from Bench. Your STL files on disk are not touched.",
      confirmLabel: "Delete project",
      danger: true,
    });
    if (!ok) return;
    await api.deleteProject(o.project.id);
    toast(`Deleted “${o.project.name}”`, "ok");
    load();
  }

  function onKey(e: KeyboardEvent) {
    const k = e.key.toLowerCase();
    if (e.ctrlKey && k === "n") {
      e.preventDefault();
      create();
    } else if (e.ctrlKey && k === "f") {
      e.preventDefault();
      searchEl?.focus();
    } else if (e.key === "Escape") menuFor = null;
  }
</script>

<svelte:window onkeydown={onKey} onclick={() => (menuFor = null)} />

<div class="page">
  <div class="toolbar">
    <div class="search">
      <Icon name="search" size={14} />
      <input bind:this={searchEl} bind:value={query} placeholder="Filter projects" />
    </div>
    <label class="check muted"><input type="checkbox" bind:checked={showArchived} /> Archived</label>
    <div class="grow"></div>
    {#if filtered.length}
      <div class="totals mono">
        <span><span class="faint">Filament</span> {grams(grand.weight)}</span>
        <span><span class="faint">Prints</span> {money(grand.prints)}</span>
        {#if grand.bom > 0}<span><span class="faint">Electronics</span> {money(grand.bom)}</span>{/if}
      </div>
    {/if}
    <button class="primary" onclick={create} title="Ctrl+N"><Icon name="plus" size={14} /> New project</button>
  </div>

  {#if items === null}
    <div class="grid">
      {#each Array(3) as _}<div class="card skeleton"></div>{/each}
    </div>
  {:else if filtered.length === 0}
    <div class="empty fade-in">
      <div class="icon-wrap"><Icon name="box" size={20} /></div>
      {#if query}
        <h2>No projects match “{query}”</h2>
      {:else}
        <h2>No print projects yet</h2>
        <p>A project groups the STL files for one build. Bench estimates filament from them and prices them at your supplier's rates.</p>
        <button class="primary" onclick={create}><Icon name="plus" size={14} /> Create your first project</button>
      {/if}
    </div>
  {:else}
    {#if templates.length}
      <h3 class="section">Templates <span class="faint">· click one to start a new project from it</span></h3>
      <div class="grid fade-in">
        {#each templates as o (o.project.id)}{@render card(o)}{/each}
      </div>
      {#if projects.length}<h3 class="section">Projects</h3>{/if}
    {/if}
    <div class="grid fade-in">
      {#each projects as o (o.project.id)}{@render card(o)}{/each}
    </div>
  {/if}
</div>

{#snippet card(o: ProjectOverview)}
        {@const b = bomFor(o)}
        {@const t = o.totals}
        <div
          class="card"
          class:archived={o.project.archived}
          class:template={o.project.isTemplate}
          role="button"
          tabindex="0"
          title={o.project.isTemplate ? "Start a new project from this template" : ""}
          onclick={() => open(o)}
          onkeydown={(e) => e.key === "Enter" && open(o)}
        >
          <div class="head">
            <div class="title truncate">{o.project.name}</div>
            {#if o.project.isTemplate}<span class="badge link">Template</span>{/if}
            {#if o.project.archived}<span class="badge">Archived</span>{/if}
            <button
              class="sm icon ghost menu-btn"
              aria-label="Project actions"
              onclick={(e) => {
                e.stopPropagation();
                menuFor = menuFor === o.project.id ? null : o.project.id;
              }}><Icon name="more" /></button
            >
            {#if menuFor === o.project.id}
              <div class="menu" role="menu" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={() => {}}>
                {#if o.project.isTemplate}
                  <button class="ghost" onclick={() => useTemplate(o)}><Icon name="plus" size={14} /> New project from this</button>
                  <button class="ghost" onclick={() => { menuFor = null; go({ view: "project", id: o.project.id, tab: "models" }); }}><Icon name="edit" size={14} /> Edit template</button>
                {:else}
                  <button class="ghost" onclick={() => duplicate(o)}><Icon name="layers" size={14} /> Duplicate</button>
                  <button class="ghost" onclick={() => saveAsTemplate(o)}><Icon name="file" size={14} /> Save as template</button>
                {/if}
                <button class="ghost" onclick={() => rename(o)}><Icon name="edit" size={14} /> Rename</button>
                <button class="ghost" onclick={() => toggleArchive(o)}><Icon name="archive" size={14} /> {o.project.archived ? "Unarchive" : "Archive"}</button>
                <button class="ghost danger" onclick={() => remove(o)}><Icon name="trash" size={14} /> Delete</button>
              </div>
            {/if}
          </div>

          <div class="meta muted">
            {t.files} {t.files === 1 ? "model" : "models"}
            {#if t.pending}<span class="badge warn"><span class="dot"></span>analysing {t.pending}</span>{/if}
            {#if t.missing}<span class="badge danger">{t.missing} missing</span>{/if}
            <span class="faint">· {ago(o.project.updatedAt)}</span>
          </div>

          {#if o.materials.length}
            <div class="bar" aria-hidden="true">
              {#each o.materials as m}
                <span style:flex={m.weightG} style:background={m.color || "#666"} title="{m.name} {grams(m.weightG)}"></span>
              {/each}
            </div>
          {/if}

          <div class="figures">
            <div class="stat">
              <span class="label">Filament</span>
              <span class="value sm">{grams(t.weightG)}</span>
            </div>
            <div class="stat">
              <span class="label">Supplier quote</span>
              <span class="value sm">{money(t.supplierCost)}</span>
            </div>
            {#if b}
              <div class="stat">
                <span class="label">Electronics</span>
                <span class="value sm">{money(b.bom.cost)}</span>
              </div>
            {/if}
          </div>

          {#if b}
            <div class="foot">
              <span class="badge link"><Icon name="link" size={11} /> {b.project.name}</span>
              {#if b.bom.shortLines}<span class="badge warn">{b.bom.shortLines} short</span>{:else}<span class="badge ok">BOM in stock</span>{/if}
            </div>
          {/if}
        </div>
{/snippet}

<style>
  .page {
    height: 100%;
    overflow: auto;
    padding: 16px 20px 32px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-bottom: 16px;
  }
  .search {
    width: 280px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
  }
  .totals {
    display: flex;
    gap: 16px;
    font-size: 12.5px;
  }
  .section {
    margin: 4px 0 10px;
    font-size: 12px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--body);
  }
  .section .faint {
    text-transform: none;
    letter-spacing: 0;
    font-weight: 400;
  }
  .grid + .section {
    margin-top: 22px;
  }
  .card.template {
    border-style: dashed;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(290px, 1fr));
    gap: 12px;
  }
  .card {
    position: relative;
    display: grid;
    gap: 12px;
    padding: 16px;
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
    background: var(--bg);
    cursor: pointer;
    transition:
      border-color 0.12s,
      background 0.12s;
  }
  .card:hover {
    border-color: var(--border-strong);
    background: var(--surface);
  }
  .card.archived {
    opacity: 0.6;
  }
  .skeleton {
    height: 168px;
    background: linear-gradient(90deg, var(--surface) 0%, var(--surface-2) 50%, var(--surface) 100%);
    background-size: 200% 100%;
    animation: shimmer 1.2s infinite;
  }
  @keyframes shimmer {
    to {
      background-position: -200% 0;
    }
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .title {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    flex: 1;
  }
  .menu-btn {
    opacity: 0;
    margin-right: -6px;
  }
  .card:hover .menu-btn,
  .menu-btn:focus-visible {
    opacity: 1;
  }
  .menu {
    position: absolute;
    top: 42px;
    right: 10px;
    z-index: 5;
    display: grid;
    min-width: 150px;
    padding: 4px;
    background: var(--surface);
    border: 1px solid var(--border-strong);
    border-radius: 8px;
    box-shadow: 0 12px 32px rgb(0 0 0 / 0.5);
  }
  .menu button {
    justify-content: flex-start;
    height: 30px;
    color: var(--ink);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: 12.5px;
    margin-top: -6px;
  }
  .bar {
    display: flex;
    height: 4px;
    border-radius: 2px;
    overflow: hidden;
    gap: 2px;
    background: var(--surface-2);
  }
  .figures {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(80px, 1fr));
    gap: 8px;
  }
  .value.sm {
    font-size: 16px;
    line-height: 22px;
  }
  .foot {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
</style>
