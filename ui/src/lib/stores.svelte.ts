// App-wide state: navigation, materials, Pandora inventory, toasts and dialogs.
import { api, type BomOp, type Material, type PandoraConfig, type Snapshot } from "./api";

// ---------------- navigation ----------------

export type ProjectTab = "models" | "bom" | "cost";
export type Route =
  | { view: "projects" }
  | { view: "materials" }
  | { view: "project"; id: number; tab: ProjectTab }
  | { view: "parts"; filter?: "low"; partId?: number }
  | { view: "boms"; id?: number }
  | { view: "settings" };

export type Section = "prints" | "inventory" | "settings";

const ROUTE_KEY = "bench.route";
function initialRoute(): Route {
  try {
    const r = JSON.parse(localStorage.getItem(ROUTE_KEY) ?? "null");
    if (r && typeof r.view === "string") return r as Route;
  } catch {}
  return { view: "projects" };
}

export const nav = $state<{ route: Route; back: Route[]; forward: Route[] }>({
  route: initialRoute(),
  back: [],
  forward: [],
});

const HISTORY_LIMIT = 50;
const sameRoute = (a: Route, b: Route) => JSON.stringify(a) === JSON.stringify(b);

function show(route: Route) {
  nav.route = route;
  localStorage.setItem(ROUTE_KEY, JSON.stringify(route));
}

/** Navigate to a route, recording the current one in the back history.
 *  `replace` swaps the current entry instead (e.g. arrowing through a list). */
export function go(route: Route, opts: { replace?: boolean } = {}) {
  if (sameRoute(route, nav.route)) return;
  if (opts.replace) return show(route);
  nav.back.push($state.snapshot(nav.route) as Route);
  if (nav.back.length > HISTORY_LIMIT) nav.back.shift();
  nav.forward.length = 0;
  show(route);
}

/** Alt+Left / mouse back button. */
export function back() {
  const prev = nav.back.pop();
  if (!prev) return;
  nav.forward.push($state.snapshot(nav.route) as Route);
  show(prev);
}

/** Alt+Right / mouse forward button. */
export function forward() {
  const next = nav.forward.pop();
  if (!next) return;
  nav.back.push($state.snapshot(nav.route) as Route);
  show(next);
}

export function sectionOf(r: Route): Section {
  switch (r.view) {
    case "parts":
    case "boms":
      return "inventory";
    case "settings":
      return "settings";
    default:
      return "prints";
  }
}

/** Viewer toggles that should survive switching models. */
export const viewerPrefs = $state({ walls: false });

// ---------------- materials ----------------

export const materials = $state<{ list: Material[] }>({ list: [] });

export async function loadMaterials() {
  materials.list = await api.listMaterials();
}

export const materialById = (id: number | null | undefined) =>
  id == null ? undefined : materials.list.find((m) => m.id === id);

// ---------------- Pandora ----------------

export const pandora = $state<{
  snapshot: Snapshot | null;
  config: PandoraConfig | null;
  syncing: boolean;
  /** A BOM write is in flight. */
  saving: boolean;
  error: string | null;
}>({ snapshot: null, config: null, syncing: false, saving: false, error: null });

export async function loadPandora() {
  const [config, snapshot] = await Promise.all([api.pandoraConfig(), api.pandoraSnapshot()]);
  pandora.config = config;
  pandora.snapshot = snapshot;
}

export async function syncPandora(opts: { quiet?: boolean } = {}) {
  if (pandora.syncing) return;
  pandora.syncing = true;
  pandora.error = null;
  try {
    pandora.snapshot = await api.pandoraSync();
    if (!opts.quiet) toast(`Inventory synced · ${pandora.snapshot.parts.length} parts`, "ok");
  } catch (e) {
    pandora.error = String(e);
    if (!opts.quiet) toast(String(e), "error");
  } finally {
    pandora.syncing = false;
  }
}

/**
 * Writes a BOM change to Pandora and swaps in the fresh inventory.
 * Returns the new BOM id for `createProject`, `undefined` on failure (already toasted).
 */
export async function editBom(op: BomOp, done?: string): Promise<number | null | undefined> {
  pandora.saving = true;
  try {
    const res = await api.pandoraBom(op);
    pandora.snapshot = res.snapshot;
    if (done) toast(done, "ok");
    return res.createdId;
  } catch (e) {
    toast(String(e), "error");
    return undefined;
  } finally {
    pandora.saving = false;
  }
}

export const isPandoraConnected = () => Boolean(pandora.config?.url && pandora.config.hasToken);

// ---------------- toasts ----------------

export type ToastKind = "ok" | "error" | "info";
export const toasts = $state<{ list: { id: number; text: string; kind: ToastKind }[] }>({ list: [] });
let toastId = 0;

export function toast(text: string, kind: ToastKind = "info") {
  const id = ++toastId;
  toasts.list.push({ id, text, kind });
  setTimeout(() => (toasts.list = toasts.list.filter((t) => t.id !== id)), kind === "error" ? 6000 : 3200);
}

// ---------------- dialogs ----------------

type DialogBase = { title: string; message?: string; confirmLabel?: string; danger?: boolean };
export type Dialog =
  | (DialogBase & { kind: "confirm"; resolve: (ok: boolean) => void })
  | (DialogBase & { kind: "prompt"; value: string; placeholder?: string; resolve: (v: string | null) => void });

export const dialogs = $state<{ current: Dialog | null }>({ current: null });

export const confirmDialog = (d: DialogBase) =>
  new Promise<boolean>((resolve) => (dialogs.current = { ...d, kind: "confirm", resolve }));

export const promptDialog = (d: DialogBase & { value?: string; placeholder?: string }) =>
  new Promise<string | null>(
    (resolve) => (dialogs.current = { ...d, kind: "prompt", value: d.value ?? "", resolve }),
  );

// ---------------- command palette ----------------

export const palette = $state({ open: false });
