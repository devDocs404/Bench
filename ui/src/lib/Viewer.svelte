<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "./api";
  import Icon from "./ui/Icon.svelte";
  import { ModelViewer, type ViewName, type ViewerSource } from "./viewer";
  import { viewerPrefs } from "./stores.svelte";

  type Walls = { minMm: number; preferredMm: number; scale: number };
  let {
    fileId = null,
    source = null,
    color,
    walls,
  }: { fileId?: number | null; source?: ViewerSource | null; color?: string; walls?: Walls } = $props();

  /** The model to show: an explicit source, else the project file. */
  const model = $derived<ViewerSource | null>(
    source ??
      (fileId == null
        ? null
        : { key: `f${fileId}`, mesh: () => api.getMesh(fileId!), thickness: () => api.getThicknessMap(fileId!) }),
  );
  /** Numeric id for the three.js scene (the standalone viewer shows one model, id 0). */
  const sceneId = $derived(fileId ?? 0);

  let host: HTMLDivElement;
  let viewer = $state.raw<ModelViewer | null>(null);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let wallsError = $state<string | null>(null);
  let wallsBusy = $state(false);
  let wireframe = $state(false);
  let ortho = $state(false);
  let grid = $state(true);
  let bbox = $state(false);
  let full = $state(false);
  let loadToken = 0;
  let wallsToken = 0;
  /** Bumped each time a model is (re)built, so wall colours are re-applied to the new mesh. */
  let shown = $state.raw<{ id: number; key: string; thickness: () => Promise<Float32Array>; n: number } | null>(null);

  // Recently viewed meshes and wall maps, so switching back is instant. Least recently
  // used entries go first once the total passes the budget; the one on screen always stays.
  const BUDGET_BYTES = 64 * 1024 * 1024;
  const cache = new Map<string, Float32Array>();
  const pending = new Map<string, Promise<Float32Array>>();
  let cachedBytes = 0;

  function remember(key: string, data: Float32Array) {
    const old = cache.get(key);
    if (old) cachedBytes -= old.byteLength;
    cache.delete(key);
    cache.set(key, data);
    cachedBytes += data.byteLength;
    for (const [k, v] of cache) {
      if (cachedBytes <= BUDGET_BYTES) break;
      if (k === key || k === `m${model?.key}` || k === `t${model?.key}`) continue;
      cache.delete(k);
      cachedBytes -= v.byteLength;
    }
  }

  function cached(key: string, load: () => Promise<Float32Array>): Promise<Float32Array> {
    const hit = cache.get(key);
    if (hit) {
      cache.delete(key); // move to most-recently-used
      cache.set(key, hit);
      return Promise.resolve(hit);
    }
    let p = pending.get(key);
    if (!p) {
      p = load()
        .then((d) => (remember(key, d), d))
        .finally(() => pending.delete(key));
      pending.set(key, p);
    }
    return p;
  }

  onMount(() => {
    viewer = new ModelViewer(host);
    return () => {
      viewer?.dispose();
      viewer = null;
      cache.clear();
      cachedBytes = 0;
    };
  });

  $effect(() => {
    const m = model;
    const id = sceneId;
    const c = color;
    if (!viewer) return;
    const token = ++loadToken;
    error = null;
    if (m == null) {
      viewer.clear();
      shown = null;
      loading = false;
      return;
    }
    loading = !cache.has(`m${m.key}`);
    cached(`m${m.key}`, m.mesh)
      .then((positions) => {
        if (token !== loadToken || !viewer) return; // a newer selection won
        viewer.clear();
        viewer.setModel(id, positions, c);
        viewer.setWireframe(wireframe);
        viewer.setBoundingBox(bbox);
        shown = { id, key: m.key, thickness: m.thickness, n: token };
      })
      .catch((e) => token === loadToken && (error = String(e)))
      .finally(() => token === loadToken && (loading = false));
  });

  // Thin-wall colouring: measured once per model, then cached with the meshes.
  $effect(() => {
    const s = shown;
    const on = viewerPrefs.walls;
    const w = walls;
    const v = viewer;
    const token = ++wallsToken;
    wallsError = null;
    wallsBusy = false;
    if (!v || !s) return;
    if (!on || !w) {
      v.setThickness(s.id, null);
      return;
    }
    wallsBusy = !cache.has(`t${s.key}`);
    cached(`t${s.key}`, s.thickness)
      .then((map) => {
        if (token === wallsToken) v.setThickness(s.id, map, w.minMm, w.preferredMm, w.scale);
      })
      .catch((e) => token === wallsToken && (wallsError = String(e)))
      .finally(() => token === wallsToken && (wallsBusy = false));
  });

  $effect(() => viewer?.setWireframe(wireframe));
  $effect(() => viewer?.setOrthographic(ortho));
  $effect(() => viewer?.setGrid(grid));
  $effect(() => viewer?.setBoundingBox(bbox));

  function onKey(e: KeyboardEvent) {
    if (full && e.key === "Escape") {
      e.preventDefault();
      e.stopImmediatePropagation(); // don't also clear the model selection
      full = false;
    }
  }

  const views: [ViewName, string][] = [
    ["iso", "3D"],
    ["front", "F"],
    ["back", "B"],
    ["left", "L"],
    ["right", "R"],
    ["top", "T"],
    ["bottom", "Bt"],
  ];
</script>

<svelte:window onkeydowncapture={onKey} />

<div class="viewer" class:full>
  <div class="canvas" bind:this={host}></div>

  <div class="bar top">
    <div class="group">
      {#each views as [v, label]}
        <button onclick={() => viewer?.setView(v)} title="{v} view">{label}</button>
      {/each}
    </div>
    <div class="group">
      <button onclick={() => viewer?.fit()} title="Fit model in view"><Icon name="target" size={13} /></button>
      <button class:on={ortho} onclick={() => (ortho = !ortho)} title="Orthographic">Ortho</button>
      <button class:on={wireframe} onclick={() => (wireframe = !wireframe)} title="Wireframe"><Icon name="wire" size={13} /></button>
      <button class:on={grid} onclick={() => (grid = !grid)} title="Grid & axes"><Icon name="grid" size={13} /></button>
      <button class:on={bbox} onclick={() => (bbox = !bbox)} title="Bounding box"><Icon name="box" size={13} /></button>
      {#if walls}
        <button class:on={viewerPrefs.walls} onclick={() => (viewerPrefs.walls = !viewerPrefs.walls)} title="Colour thin walls">Walls</button>
      {/if}
      <button class:on={full} onclick={() => (full = !full)} title={full ? "Exit full screen (Esc)" : "Full screen"}>
        <Icon name={full ? "shrink" : "expand"} size={13} />
      </button>
    </div>
  </div>

  {#if walls && viewerPrefs.walls && shown}
    <div class="legend">
      {#if wallsBusy}<span class="spinner sm"></span> Measuring walls…
      {:else if wallsError}<span class="err-text" title={wallsError}>Couldn't measure walls</span>
      {:else}
        <span><i style:background="#f04545"></i>under {walls.minMm} mm</span>
        <span><i style:background="#f59e1a"></i>under {walls.preferredMm} mm</span>
        <span><i style:background="#9ea3a8"></i>OK</span>
      {/if}
    </div>
  {/if}

  {#if loading}<div class="overlay"><span class="spinner"></span></div>{/if}
  {#if error}<div class="overlay err">{error}</div>{/if}
  {#if model == null && !loading}<div class="overlay muted">No preview</div>{/if}
  <div class="hint faint">Drag to orbit · right-drag to pan · scroll to zoom</div>
</div>

<style>
  .viewer.full {
    position: fixed;
    inset: 0;
    z-index: 100;
  }
  .err-text {
    color: var(--danger, #f04545);
  }
  .legend {
    position: absolute;
    left: 8px;
    bottom: 8px;
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 4px 8px;
    border-radius: 7px;
    font-size: 11.5px;
    color: var(--body);
    background: rgb(17 17 17 / 0.85);
    border: 1px solid var(--border);
  }
  .legend span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .legend i {
    width: 9px;
    height: 9px;
    border-radius: 2px;
  }
  .viewer {
    position: relative;
    height: 100%;
    overflow: hidden;
    background: #0d0d0d;
  }
  .canvas {
    position: absolute;
    inset: 0;
  }
  .canvas :global(canvas) {
    display: block;
    width: 100%;
    height: 100%;
  }
  .bar {
    position: absolute;
    left: 8px;
    right: 8px;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    justify-content: space-between;
    pointer-events: none;
  }
  .top {
    top: 8px;
  }
  .group {
    display: flex;
    gap: 1px;
    padding: 2px;
    border-radius: 7px;
    background: rgb(17 17 17 / 0.85);
    border: 1px solid var(--border);
    backdrop-filter: blur(6px);
    pointer-events: auto;
  }
  .group button {
    height: 24px;
    min-width: 26px;
    padding: 0 6px;
    border: none;
    background: transparent;
    color: var(--body);
    font-size: 11px;
    font-family: var(--mono);
    border-radius: 5px;
  }
  .group button:hover {
    color: var(--ink);
    background: var(--surface-3);
  }
  .group button.on {
    color: var(--ink);
    background: var(--surface-3);
    box-shadow: inset 0 0 0 1px var(--border-strong);
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    pointer-events: none;
  }
  .err {
    color: var(--danger);
    padding: 1rem;
    text-align: center;
  }
  .spinner {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 2px solid var(--border-strong);
    border-top-color: var(--ink);
    animation: spin 0.7s linear infinite;
  }
  .spinner.sm {
    width: 11px;
    height: 11px;
    border-width: 1.5px;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .hint {
    position: absolute;
    left: 10px;
    bottom: 8px;
    font-size: 11px;
    pointer-events: none;
    opacity: 0;
    transition: opacity 0.2s;
  }
  .viewer:hover .hint {
    opacity: 1;
  }
</style>
