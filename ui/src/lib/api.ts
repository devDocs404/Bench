// Typed wrappers over the Tauri commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Adhesion = "none" | "skirt" | "brim";

export interface PrintSettings {
  infillPercent: number;
  wallCount: number;
  nozzleDiameterMm: number;
  layerHeightMm: number;
  topLayers: number;
  bottomLayers: number;
  scale: number;
  lineOverlapPercent: number;
  adhesion: Adhesion;
  brimWidthMm: number;
  firstLayerHeightMm: number;
  calibrationFactor: number;
  preferredWallMm: number;
  minWallMm: number;
}

export interface Project {
  id: number;
  name: string;
  description: string;
  notes: string;
  archived: boolean;
  materialId: number | null;
  settings: PrintSettings;
  pandoraProjectId: number | null;
  /** A template: a starting point for new projects, kept out of totals. */
  isTemplate: boolean;
  quote: Partial<QuoteSettings> | null;
  createdAt: number;
  updatedAt: number;
  fileCount: number;
}

export interface MeshStats {
  version: number;
  triangles: number;
  vertices: number;
  bboxMin: [number, number, number];
  bboxMax: [number, number, number];
  surfaceArea: number;
  volume: number;
  inverted: boolean;
  areaUp: number;
  areaDown: number;
  areaSide: number;
  footprintPerimeter: number;
  footprintArea: number;
  thickness?: Thickness;
}

/** A model opened in the standalone viewer (`view_file`). */
export interface ViewedFile {
  path: string;
  name: string;
  /** Key for `viewMesh` / `viewThickness`. */
  hash: string;
  stats: MeshStats;
}

/** Area-weighted wall-thickness histogram (0.1 mm bins, 0–3 mm). */
export interface Thickness {
  hist: number[];
  measuredArea: number;
  minMm: number | null;
}

export type FileStatus = "pending" | "ready" | "error" | "missing";

export interface FileRecord {
  id: number;
  projectId: number;
  path: string;
  name: string;
  format: string;
  sizeBytes: number;
  mtimeMs: number;
  hash: string | null;
  status: FileStatus;
  error: string | null;
  stats: MeshStats | null;
  materialId: number | null;
  slicerWeightG: number | null;
  /** Print time per copy from a slicer file, seconds. */
  slicerTimeS: number | null;
  slicerSource: string | null;
  /** Copies of this model the project needs. */
  quantity: number;
  addedAt: number;
  analyzedAt: number | null;
}

export interface Estimate {
  geometricVolumeMm3: number;
  shellVolumeMm3: number;
  infillVolumeMm3: number;
  overlapVolumeMm3: number;
  adhesionVolumeMm3: number;
  materialVolumeMm3: number;
  weightG: number;
}

export interface SlicerReport {
  slicer: string;
  grams: number | null;
  lengthMm: number | null;
  timeS: number | null;
  diameterMm: number;
  objects: Record<string, number>;
}

export interface SlicerImport {
  path: string;
  name: string;
  report: SlicerReport | null;
  error: string | null;
  assignments: { fileId: number; share: number; copies: number }[];
}

/** How a job is priced. Stored per project; defaults live in app settings. */
export interface QuoteSettings {
  /** Who prints the parts: the supplier at ₹/g, or your own printer. */
  basis: "supplier" | "own";
  /** Own printer: machine time incl. electricity and wear, ₹/hour. */
  machineRate: number;
  /** Average extrusion rate for models without a slicer time, mm³/s. */
  flowMm3s: number;
  /** Design, assembly, post-processing: ₹ per unit. */
  labourPerUnit: number;
  /** Fixed per job: setup, packaging, delivery. */
  fixedCost: number;
  /** Include the linked electronics BOM. */
  includeBom: boolean;
  marginPct: number;
  units: number;
  customer: string;
  notes: string;
  /** Quote number shown on the PDF. */
  ref: string;
  /** Your name / business and contact, printed at the top of the quote. */
  seller: string;
  /** Days the quote is valid. */
  validDays: number;
}

export interface FileSummary extends FileRecord {
  effectiveMaterialId: number | null;
  estimate: Estimate | null;
  weightG: number | null;
  weightSource: "slicer" | "estimate" | null;
  /** For the whole line: quantity × one piece. */
  filamentCost: number | null;
  supplierCost: number | null;
}

export interface MaterialTotal {
  materialId: number | null;
  name: string;
  color: string;
  supplierRate: number;
  weightG: number;
  filamentCost: number;
  supplierCost: number;
  files: number;
}

export interface Totals {
  files: number;
  /** Printed pieces: the sum of every model's quantity. */
  pieces: number;
  analyzed: number;
  pending: number;
  errors: number;
  missing: number;
  volumeMm3: number;
  weightG: number;
  filamentCost: number;
  supplierCost: number;
  unpricedFiles: number;
  slicerFiles: number;
  slicerWeightG: number;
  slicerEstimateG: number;
}

export interface ProjectSummary {
  project: Project;
  files: FileSummary[];
  totals: Totals;
  byMaterial: MaterialTotal[];
}

export interface ProjectOverview {
  project: Project;
  totals: Totals;
  materials: MaterialTotal[];
}

export interface Material {
  id: number;
  name: string;
  kind: string;
  brand: string;
  color: string;
  density: number;
  spoolWeightG: number;
  spoolPrice: number;
  remainingG: number;
  supplierRate: number;
  isDefault: boolean;
}

// ---- Pandora (inventory + BOM editing) ----

export interface SupplierLink {
  supplier: string;
  partNumber: string | null;
  url: string | null;
  unitPrice: number | null;
  currency: string | null;
}

export interface Part {
  id: number;
  name: string;
  category: string;
  value: string | null;
  package: string | null;
  location: string | null;
  specs: string | null;
  notes: string | null;
  quantity: number;
  minStock: number;
  reserved: number;
  available: number;
  lowStock: boolean;
  unitPriceInr: number | null;
  suppliers: SupplierLink[];
}

export interface BomLine {
  id: number;
  partId: number | null;
  refDes: string | null;
  rawText: string | null;
  requiredQty: number;
}

export interface PandoraProject {
  id: number;
  name: string;
  status: string;
  notes: string | null;
  updatedAt: number;
  lines: BomLine[];
}

export interface Snapshot {
  syncedAt: number;
  parts: Part[];
  projects: PandoraProject[];
  /** Remembered BOM matches: normalised key → part id. */
  remembered: [string, number][];
}

export interface LineInput {
  partId: number | null;
  rawText?: string | null;
  refDes?: string | null;
  requiredQty: number;
}

export type BomOp =
  | { op: "createProject"; name: string; notes: string | null; lines?: LineInput[]; remember?: [string, number][] }
  | { op: "updateProject"; id: number; name: string; notes: string | null }
  | { op: "setStatus"; id: number; status: "planned" | "cancelled" }
  | { op: "deleteProject"; id: number }
  | { op: "addLines"; projectId: number; lines: LineInput[]; replace?: boolean; remember?: [string, number][] }
  | { op: "updateLine"; id: number; line: LineInput }
  | { op: "removeLine"; id: number };

export interface BomEditResult {
  createdId: number | null;
  snapshot: Snapshot;
}

export interface PandoraConfig {
  url: string;
  hasToken: boolean;
}

export const api = {
  projectOverviews: (includeArchived = false) =>
    invoke<ProjectOverview[]>("project_overviews", { includeArchived }),
  createProject: (name: string) => invoke<Project>("create_project", { name }),
  duplicateProject: (id: number, name: string, asTemplate: boolean) =>
    invoke<Project>("duplicate_project", { id, name, asTemplate }),
  setProjectTemplate: (id: number, isTemplate: boolean) => invoke<void>("set_project_template", { id, isTemplate }),
  updateProject: (p: Pick<Project, "id" | "name" | "description" | "notes" | "archived">) =>
    invoke<Project>("update_project", p),
  setProjectSettings: (id: number, materialId: number | null, settings: PrintSettings) =>
    invoke<Project>("set_project_settings", { id, materialId, settings }),
  linkPandoraProject: (id: number, pandoraProjectId: number | null) =>
    invoke<Project>("link_pandora_project", { id, pandoraProjectId }),
  deleteProject: (id: number) => invoke<void>("delete_project", { id }),
  projectSummary: (id: number) => invoke<ProjectSummary>("project_summary", { id }),
  importPaths: (projectId: number, paths: string[]) =>
    invoke<FileRecord[]>("import_paths", { projectId, paths }),
  removeFiles: (ids: number[]) => invoke<void>("remove_files", { ids }),
  openFileExternal: (fileId: number) => invoke<void>("open_file_external", { fileId }),
  openDataDir: () => invoke<void>("open_data_dir"),
  setFileMaterial: (id: number, materialId: number | null) =>
    invoke<void>("set_file_material", { id, materialId }),
  readSlicerFiles: (projectId: number, paths: string[]) =>
    invoke<SlicerImport[]>("read_slicer_files", { projectId, paths }),
  applySlicer: (fileId: number, grams: number | null, timeS: number | null, source: string) =>
    invoke<void>("apply_slicer", { fileId, grams, timeS, source }),
  setProjectQuote: (id: number, quote: QuoteSettings) => invoke<void>("set_project_quote", { id, quote }),
  readTextFile: (path: string) => invoke<string>("read_text_file", { path }),
  getSetting: (key: string) => invoke<string | null>("get_setting", { key }),
  putSetting: (key: string, value: string) => invoke<void>("put_setting", { key, value }),
  setFileQuantity: (id: number, quantity: number) => invoke<void>("set_file_quantity", { id, quantity }),
  setSlicerWeight: (id: number, grams: number | null) =>
    invoke<void>("set_slicer_weight", { id, grams }),
  checkFiles: (projectId: number) => invoke<number>("check_files", { projectId }),
  /** Raw triangle soup, 9 floats per triangle. */
  /** Wall thickness per triangle, mm (-1 = not measured). */
  getThicknessMap: async (fileId: number) =>
    new Float32Array(await invoke<ArrayBuffer>("get_thickness_map", { fileId })),
  getMesh: async (fileId: number) =>
    new Float32Array(await invoke<ArrayBuffer>("get_mesh", { fileId })),
  // Standalone viewer (a double-clicked .stl; nothing is saved to a project).
  /** The model this viewer window was opened for; null in the main window. */
  viewerTarget: () => invoke<string | null>("viewer_target"),
  viewFile: (path: string) => invoke<ViewedFile>("view_file", { path }),
  viewMesh: async (hash: string) => new Float32Array(await invoke<ArrayBuffer>("view_mesh", { hash })),
  viewThickness: async (hash: string, inverted: boolean) =>
    new Float32Array(await invoke<ArrayBuffer>("view_thickness", { hash, inverted })),
  showMainWindow: () => invoke<void>("show_main_window"),
  listMaterials: () => invoke<Material[]>("list_materials"),
  saveMaterial: (material: Material) => invoke<Material>("save_material", { material }),
  deleteMaterial: (id: number) => invoke<void>("delete_material", { id }),
  pandoraConfig: () => invoke<PandoraConfig>("pandora_config"),
  pandoraSaveConfig: (url: string, token: string | null) =>
    invoke<void>("pandora_save_config", { url, token }),
  pandoraSnapshot: () => invoke<Snapshot | null>("pandora_snapshot"),
  pandoraSync: () => invoke<Snapshot>("pandora_sync"),
  pandoraBom: (op: BomOp) => invoke<BomEditResult>("pandora_bom", { op }),
};

export const onFileUpdated = (cb: (f: FileRecord) => void): Promise<UnlistenFn> =>
  listen<FileRecord>("file-updated", (e) => cb(e.payload));
