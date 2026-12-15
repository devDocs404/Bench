// CAD / design source files: listed above the printable models, opened in the CAD app,
// never analysed or priced. Mirrors CAD_EXTENSIONS in crates/bench-core/src/model.rs.
import { api } from "./api";
import { toast } from "./stores.svelte";

export const CAD_EXTENSIONS = ["step", "stp", "3mf", "scad", "iges", "igs", "f3d", "fcstd"];

/** A sliced `.gcode.3mf` is a slicer file, not CAD. */
export function isCadPath(path: string): boolean {
  const p = path.toLowerCase();
  if (p.endsWith(".gcode.3mf")) return false;
  const ext = p.split(".").pop() ?? "";
  return CAD_EXTENSIONS.includes(ext);
}

export const isCad = (f: { path: string }) => isCadPath(f.path);

/** Opens a project file in the program Windows associates with its type. */
export async function openExternal(fileId: number) {
  try {
    await api.openFileExternal(fileId);
  } catch (e) {
    toast(String(e), "error");
  }
}
