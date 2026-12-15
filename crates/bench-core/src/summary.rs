//! Project roll-ups. Estimates are computed on demand from cached stats, so
//! changing settings never requires re-reading a mesh. All money is ₹.

use crate::db::Db;
use crate::estimate::{estimate, Estimate};
use crate::model::{FileRecord, FileStatus, Material, Project};
use crate::Result;
use serde::Serialize;
use std::collections::HashMap;

/// Density used when a file has no material at all (PLA).
const FALLBACK_DENSITY: f64 = 1.24;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WeightSource {
    Slicer,
    Estimate,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSummary {
    #[serde(flatten)]
    pub file: FileRecord,
    /// The material actually used: the file override or the project default.
    pub effective_material_id: Option<i64>,
    pub estimate: Option<Estimate>,
    /// Slicer weight when entered, otherwise the estimate.
    pub weight_g: Option<f64>,
    pub weight_source: Option<WeightSource>,
    /// Own filament cost (spool price ÷ spool weight × weight).
    pub filament_cost: Option<f64>,
    /// Supplier price (₹/g × weight); `None` when the material has no supplier rate.
    pub supplier_cost: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialTotal {
    pub material_id: Option<i64>,
    pub name: String,
    pub color: String,
    pub supplier_rate: f64,
    pub weight_g: f64,
    pub filament_cost: f64,
    pub supplier_cost: f64,
    pub files: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub files: usize,
    /// Printed pieces: the sum of every model's quantity.
    pub pieces: i64,
    pub analyzed: usize,
    pub pending: usize,
    pub errors: usize,
    pub missing: usize,
    pub volume_mm3: f64,
    pub weight_g: f64,
    pub filament_cost: f64,
    pub supplier_cost: f64,
    /// Analysed files whose material has no supplier rate (excluded from `supplier_cost`).
    pub unpriced_files: usize,
    /// Files with a slicer weight, and their estimate-vs-slicer totals for calibration.
    pub slicer_files: usize,
    pub slicer_weight_g: f64,
    pub slicer_estimate_g: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub project: Project,
    pub files: Vec<FileSummary>,
    pub totals: Totals,
    pub by_material: Vec<MaterialTotal>,
}

fn summarize(project: Project, records: Vec<FileRecord>, materials: &HashMap<i64, Material>) -> ProjectSummary {
    let mut t = Totals::default();
    let mut by_mat: HashMap<Option<i64>, MaterialTotal> = HashMap::new();
    let mut files = Vec::with_capacity(records.len());

    for file in records {
        // CAD source files are listed, but never weighed, priced or counted as models.
        if crate::model::is_cad(std::path::Path::new(&file.path)) {
            files.push(FileSummary {
                file,
                effective_material_id: None,
                estimate: None,
                weight_g: None,
                weight_source: None,
                filament_cost: None,
                supplier_cost: None,
            });
            continue;
        }
        t.files += 1;
        let qty = file.quantity.max(1);
        t.pieces += qty;
        let q = qty as f64;
        match file.status {
            FileStatus::Ready => t.analyzed += 1,
            FileStatus::Pending => t.pending += 1,
            FileStatus::Error => t.errors += 1,
            FileStatus::Missing => t.missing += 1,
        }
        let mat_id = file.material_id.or(project.material_id);
        let mat = mat_id.and_then(|id| materials.get(&id));
        let density = mat.map_or(FALLBACK_DENSITY, |m| m.density);
        let est = file.stats.as_ref().map(|st| estimate(st, &project.settings, density));

        let (weight, source) = match (file.slicer_weight_g, &est) {
            (Some(w), _) => (Some(w), Some(WeightSource::Slicer)),
            (None, Some(e)) => (Some(e.weight_g), Some(WeightSource::Estimate)),
            _ => (None, None),
        };
        // Weight is per piece; costs are for the whole line (quantity × piece).
        let filament_cost = weight.map(|w| w * q * mat.map_or(0.0, Material::cost_per_gram));
        let rate = mat.map_or(0.0, |m| m.supplier_rate);
        let supplier_cost = weight.filter(|_| rate > 0.0).map(|w| w * q * rate);

        if let (Some(w), Some(e)) = (file.slicer_weight_g, &est) {
            t.slicer_files += 1;
            t.slicer_weight_g += w;
            t.slicer_estimate_g += e.weight_g;
        }
        if let Some(w) = weight {
            t.volume_mm3 += est.as_ref().map_or(0.0, |e| e.geometric_volume_mm3) * q;
            t.weight_g += w * q;
            t.filament_cost += filament_cost.unwrap_or(0.0);
            match supplier_cost {
                Some(c) => t.supplier_cost += c,
                None => t.unpriced_files += 1,
            }
            let m = by_mat.entry(mat_id).or_insert_with(|| MaterialTotal {
                material_id: mat_id,
                name: mat.map_or_else(|| "No material".into(), |m| m.name.clone()),
                color: mat.map(|m| m.color.clone()).unwrap_or_default(),
                supplier_rate: rate,
                weight_g: 0.0,
                filament_cost: 0.0,
                supplier_cost: 0.0,
                files: 0,
            });
            m.weight_g += w * q;
            m.filament_cost += filament_cost.unwrap_or(0.0);
            m.supplier_cost += supplier_cost.unwrap_or(0.0);
            m.files += 1;
        }
        files.push(FileSummary {
            file,
            effective_material_id: mat_id,
            estimate: est,
            weight_g: weight,
            weight_source: source,
            filament_cost,
            supplier_cost,
        });
    }

    let mut by_material: Vec<_> = by_mat.into_values().collect();
    by_material.sort_by(|a, b| b.weight_g.total_cmp(&a.weight_g));
    ProjectSummary { project, files, totals: t, by_material }
}

fn material_map(db: &Db) -> Result<HashMap<i64, Material>> {
    Ok(db.list_materials()?.into_iter().map(|m| (m.id, m)).collect())
}

pub fn project_summary(db: &Db, project_id: i64) -> Result<ProjectSummary> {
    let project = db.get_project(project_id)?;
    let records = db.list_files(project_id)?;
    Ok(summarize(project, records, &material_map(db)?))
}

/// Every project with its totals, for the project list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOverview {
    pub project: Project,
    pub totals: Totals,
    pub materials: Vec<MaterialTotal>,
}

pub fn project_overviews(db: &Db, include_archived: bool) -> Result<Vec<ProjectOverview>> {
    let materials = material_map(db)?;
    db.list_projects(include_archived)?
        .into_iter()
        .map(|p| {
            let records = db.list_files(p.id)?;
            let s = summarize(p, records, &materials);
            Ok(ProjectOverview { project: s.project, totals: s.totals, materials: s.by_material })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::Analysis;
    use crate::mesh::tests::cube;
    use std::path::Path;

    #[test]
    fn quantity_multiplies_line_costs_and_totals() {
        let db = Db::open_in_memory().unwrap();
        let p = db.create_project("Drawer").unwrap(); // default PLA, ₹5/g
        let shell = db.add_file(p.id, Path::new("shell.stl")).unwrap().unwrap();
        let shelf = db.add_file(p.id, Path::new("shelf.stl")).unwrap().unwrap();
        for f in [&shell, &shelf] {
            db.set_analysis(f.id, &Analysis { hash: "h".into(), stats: cube(10.0, 10.0, 10.0).stats(), size_bytes: 1, mtime_ms: 1 })
                .unwrap();
        }
        db.set_slicer_weight(shell.id, Some(100.0)).unwrap();
        db.set_slicer_weight(shelf.id, Some(10.0)).unwrap();
        db.set_file_quantity(shelf.id, 30).unwrap();

        let s = project_summary(&db, p.id).unwrap();
        let shelf_row = s.files.iter().find(|f| f.file.id == shelf.id).unwrap();
        assert_eq!(shelf_row.file.quantity, 30);
        assert_eq!(shelf_row.weight_g, Some(10.0)); // per piece
        assert!((shelf_row.supplier_cost.unwrap() - 30.0 * 10.0 * 5.0).abs() < 1e-9); // whole line
        assert_eq!(s.totals.files, 2);
        assert_eq!(s.totals.pieces, 31);
        assert!((s.totals.weight_g - (100.0 + 300.0)).abs() < 1e-9);
        assert!((s.totals.supplier_cost - 400.0 * 5.0).abs() < 1e-9);
        assert!((s.by_material[0].weight_g - 400.0).abs() < 1e-9);

        db.set_file_quantity(shelf.id, 0).unwrap(); // clamped to 1
        assert_eq!(db.get_file(shelf.id).unwrap().quantity, 1);
    }

    #[test]
    fn duplicate_and_template_copy_models_and_settings() {
        let mut db = Db::open_in_memory().unwrap();
        let p = db.create_project("Drawer").unwrap();
        let f = db.add_file(p.id, Path::new("shelf.stl")).unwrap().unwrap();
        db.set_analysis(f.id, &Analysis { hash: "h".into(), stats: cube(10.0, 10.0, 10.0).stats(), size_bytes: 1, mtime_ms: 1 })
            .unwrap();
        db.set_file_quantity(f.id, 30).unwrap();
        db.set_slicer_weight(f.id, Some(12.0)).unwrap();

        let t = db.duplicate_project(p.id, "Drawer template", true).unwrap();
        assert!(t.is_template);
        let c = db.duplicate_project(t.id, "Drawer #2", false).unwrap();
        assert!(!c.is_template);
        let s = project_summary(&db, c.id).unwrap();
        assert_eq!(s.files.len(), 1);
        assert_eq!(s.files[0].file.quantity, 30);
        assert_eq!(s.files[0].weight_g, Some(12.0));
        assert_eq!(s.totals.pieces, 30);
        // The original is untouched and separate.
        db.set_file_quantity(s.files[0].file.id, 5).unwrap();
        assert_eq!(db.get_file(f.id).unwrap().quantity, 30);
        assert!(db.duplicate_project(9999, "x", false).is_err());
    }

    #[test]
    fn cad_files_are_listed_but_not_counted() {
        let db = Db::open_in_memory().unwrap();
        let p = db.create_project("P").unwrap();
        let m = db.add_file(p.id, Path::new("a.stl")).unwrap().unwrap();
        db.set_analysis(m.id, &Analysis { hash: "h".into(), stats: cube(10.0, 10.0, 10.0).stats(), size_bytes: 1, mtime_ms: 1 })
            .unwrap();
        for name in ["case.step", "case.3mf", "lid.scad"] {
            let f = db.add_file(p.id, Path::new(name)).unwrap().unwrap();
            db.set_cad_ready(f.id, 10, 1).unwrap();
        }
        let s = project_summary(&db, p.id).unwrap();
        assert_eq!(s.files.len(), 4);
        assert_eq!(s.totals.files, 1);
        assert_eq!(s.totals.analyzed, 1);
        assert_eq!(s.by_material.iter().map(|m| m.files).sum::<usize>(), 1);
        assert!(crate::model::is_cad(Path::new("x.STEP")));
        assert!(!crate::model::is_cad(Path::new("plate.gcode.3mf")));
    }

    #[test]
    fn supplier_quote_prefers_slicer_weight() {
        let db = Db::open_in_memory().unwrap();
        let p = db.create_project("P").unwrap(); // default material PLA, ₹5/g
        let f = db.add_file(p.id, Path::new("a.stl")).unwrap().unwrap();
        let stats = cube(20.0, 20.0, 20.0).stats();
        db.set_analysis(f.id, &Analysis { hash: "h".into(), stats, size_bytes: 1, mtime_ms: 1 }).unwrap();

        let s = project_summary(&db, p.id).unwrap();
        let est = s.files[0].weight_g.unwrap();
        assert_eq!(s.files[0].weight_source, Some(WeightSource::Estimate));
        assert!((s.totals.supplier_cost - est * 5.0).abs() < 1e-9);

        db.set_slicer_weight(f.id, Some(12.0)).unwrap();
        let s = project_summary(&db, p.id).unwrap();
        assert_eq!(s.files[0].weight_source, Some(WeightSource::Slicer));
        assert!((s.totals.supplier_cost - 60.0).abs() < 1e-9);
        assert_eq!(s.totals.slicer_files, 1);
    }
}
