<script lang="ts">
  // Standalone viewer window: opened by double-clicking an .stl in Explorer.
  // Shows only the model; nothing is added to a project or saved to the database.
  import { onMount } from "svelte";
  import { api, type ViewedFile } from "./lib/api";
  import { dims, int, cm3 } from "./lib/format";
  import type { ViewerSource } from "./lib/viewer";
  import Viewer from "./lib/Viewer.svelte";

  // Bench's default wall limits (see PrintSettings::default in bench-core).
  const WALLS = { minMm: 1.2, preferredMm: 1.6, scale: 1 };

  let file = $state.raw<ViewedFile | null>(null);
  let error = $state<string | null>(null);

  const source = $derived<ViewerSource | null>(
    file && {
      key: file.hash,
      mesh: () => api.viewMesh(file!.hash),
      thickness: () => api.viewThickness(file!.hash, file!.stats.inverted),
    },
  );
  const size = $derived(file ? file.stats.bboxMax.map((v, i) => v - file!.stats.bboxMin[i]) : null);

  onMount(async () => {
    try {
      const path = await api.viewerTarget();
      if (!path) throw new Error("No model was given to this window.");
      file = await api.viewFile(path);
    } catch (e) {
      error = String(e);
    }
  });
</script>

<main>
  <header>
    <div class="name" title={file?.path}>{file?.name ?? (error ? "Couldn't open model" : "Opening…")}</div>
    {#if file && size}
      <div class="facts mono">
        <span>{dims(size)}</span>
        <span>{cm3(file.stats.volume)}</span>
        <span>{int(file.stats.triangles)} triangles</span>
      </div>
    {/if}
    <button class="sm ghost" onclick={() => api.showMainWindow()} title="Open the main Bench window">Open Bench</button>
  </header>
  <div class="stage">
    {#if error}
      <div class="error">{error}</div>
    {:else}
      <Viewer {source} walls={WALLS} />
    {/if}
  </div>
</main>

<style>
  main {
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }
  header {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--border);
    min-height: 40px;
  }
  .name {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .facts {
    display: flex;
    gap: 14px;
    color: var(--body);
    font-size: 12px;
    white-space: nowrap;
  }
  header button {
    margin-left: auto;
    flex-shrink: 0;
  }
  .stage {
    flex: 1;
    min-height: 0;
  }
  .error {
    height: 100%;
    display: grid;
    place-items: center;
    padding: 2rem;
    text-align: center;
    color: var(--danger);
  }
</style>
