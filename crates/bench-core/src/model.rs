use crate::estimate::PrintSettings;
use crate::mesh::MeshStats;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub notes: String,
    pub archived: bool,
    /// Default material for files in this project.
    pub material_id: Option<i64>,
    pub settings: PrintSettings,
    /// Linked Pandora (electronics inventory) project, for its BOM.
    pub pandora_project_id: Option<i64>,
    /// A template: a starting point for new projects, kept out of totals.
    pub is_template: bool,
    /// Quote settings (owned by the UI: rates, labour, margin, customer…).
    pub quote: Option<serde_json::Value>,
    pub created_at: i64,
    pub updated_at: i64,
    pub file_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    Pending,
    Ready,
    Error,
    Missing,
}

impl FileStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            FileStatus::Pending => "pending",
            FileStatus::Ready => "ready",
            FileStatus::Error => "error",
            FileStatus::Missing => "missing",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "ready" => FileStatus::Ready,
            "error" => FileStatus::Error,
            "missing" => FileStatus::Missing,
            _ => FileStatus::Pending,
        }
    }
}

/// A file's association with a project. Removing a record never touches the file on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileRecord {
    pub id: i64,
    pub project_id: i64,
    pub path: String,
    pub name: String,
    pub format: String,
    pub size_bytes: i64,
    pub mtime_ms: i64,
    pub hash: Option<String>,
    pub status: FileStatus,
    pub error: Option<String>,
    pub stats: Option<MeshStats>,
    /// Per-file material override; `None` uses the project default.
    pub material_id: Option<i64>,
    /// Weight reported by a slicer, entered by the user. Preferred over the estimate.
    pub slicer_weight_g: Option<f64>,
    /// Print time per copy from a slicer file, in seconds.
    pub slicer_time_s: Option<f64>,
    /// Slicer file the weight/time came from ("Cura · Base.gcode").
    pub slicer_source: Option<String>,
    /// Copies of this model the project needs (a drawer: 1 shell, 30 shelves).
    pub quantity: i64,
    pub added_at: i64,
    pub analyzed_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub brand: String,
    pub color: String,
    /// g/cm³
    pub density: f64,
    pub spool_weight_g: f64,
    pub spool_price: f64,
    pub remaining_g: f64,
    /// What the print supplier charges per gram (₹). 0 = no rate.
    pub supplier_rate: f64,
    pub is_default: bool,
}

impl Material {
    pub fn cost_per_gram(&self) -> f64 {
        if self.spool_weight_g > 0.0 {
            self.spool_price / self.spool_weight_g
        } else {
            0.0
        }
    }
}

/// Formats Bench can import now.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["stl"];
/// CAD / design source files: kept with the project and opened in the CAD app,
/// but not analysed or priced. A sliced `.gcode.3mf` is a slicer file, not CAD.
pub const CAD_EXTENSIONS: &[&str] = &["step", "stp", "3mf", "scad", "iges", "igs", "f3d", "fcstd"];
/// Formats recognised but planned for later phases.
pub const PLANNED_EXTENSIONS: &[&str] = &["obj", "amf", "ply"];

/// True for CAD source files (see [`CAD_EXTENSIONS`]).
pub fn is_cad(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    CAD_EXTENSIONS.contains(&format_of(path).as_str()) && !name.ends_with(".gcode.3mf")
}

/// True for anything Bench imports: printable models and CAD files.
pub fn is_importable(path: &Path) -> bool {
    SUPPORTED_EXTENSIONS.contains(&format_of(path).as_str()) || is_cad(path)
}

/// True for files the standalone viewer can open (double-click in Explorer).
pub fn is_viewable(path: &Path) -> bool {
    SUPPORTED_EXTENSIONS.contains(&format_of(path).as_str())
}

pub fn format_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewable_is_stl_only() {
        assert!(is_viewable(Path::new(r"C:\parts\Bracket.STL")));
        assert!(!is_viewable(Path::new("case.step")));
        assert!(!is_viewable(Path::new("plate.gcode.3mf")));
        assert!(!is_viewable(Path::new("noext")));
    }
}
