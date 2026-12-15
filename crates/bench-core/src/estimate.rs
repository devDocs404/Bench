//! Printed-material estimation.
//!
//! This is an APPROXIMATION. It models a print as:
//!   shell (walls + top/bottom skins, capped at the model volume)
//! + infill (the rest of the volume × infill %)
//! + line overlap (slicers overlap adjacent solid lines a few percent)
//! + adhesion (brim/skirt on the first layer around the bed footprint).
//! It ignores supports, purge and infill-pattern details. Defaults follow common
//! Cura defaults. Checked against two Cura-sliced PLA prints with brim:
//! 4.78 g vs 4.9 g and 125.7 g vs 125.3 g. The calibration factor (or a slicer
//! weight entered per file) corrects any remaining bias.

use crate::mesh::MeshStats;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Adhesion {
    None,
    Skirt,
    #[default]
    Brim,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct PrintSettings {
    /// 0–100
    pub infill_percent: f64,
    pub wall_count: u32,
    pub nozzle_diameter_mm: f64,
    pub layer_height_mm: f64,
    pub top_layers: u32,
    pub bottom_layers: u32,
    /// 1.0 = 100 %
    pub scale: f64,
    /// Extra material from overlapping solid lines, % of shell volume.
    pub line_overlap_percent: f64,
    pub adhesion: Adhesion,
    pub brim_width_mm: f64,
    pub first_layer_height_mm: f64,
    /// Multiplier applied to the final material volume (1.0 = none).
    pub calibration_factor: f64,
    /// Design rule: walls should be at least this thick, mm (amber below it).
    pub preferred_wall_mm: f64,
    /// Design rule: walls must not be thinner than this, mm (red below it).
    pub min_wall_mm: f64,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            infill_percent: 20.0,
            wall_count: 2,
            nozzle_diameter_mm: 0.4,
            layer_height_mm: 0.2,
            top_layers: 4,
            bottom_layers: 4,
            scale: 1.0,
            line_overlap_percent: 3.5,
            adhesion: Adhesion::Brim,
            brim_width_mm: 8.0,
            first_layer_height_mm: 0.3,
            calibration_factor: 1.0,
            preferred_wall_mm: 1.6,
            min_wall_mm: 1.2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    /// Geometric model volume after scaling, mm³. Not a print weight.
    pub geometric_volume_mm3: f64,
    pub shell_volume_mm3: f64,
    pub infill_volume_mm3: f64,
    pub overlap_volume_mm3: f64,
    pub adhesion_volume_mm3: f64,
    /// Total estimated extruded material, mm³.
    pub material_volume_mm3: f64,
    pub weight_g: f64,
}

/// Skirt geometry (Cura defaults: 1 line, 3 mm from the part).
const SKIRT_LINES: f64 = 1.0;
const SKIRT_GAP_MM: f64 = 3.0;

/// `density` in g/cm³.
pub fn estimate(stats: &MeshStats, s: &PrintSettings, density: f64) -> Estimate {
    let k = s.scale.max(0.0);
    let volume = stats.volume * k * k * k;
    let area = |a: f64| a * k * k;

    let wall = s.wall_count as f64 * s.nozzle_diameter_mm;
    let top = s.top_layers as f64 * s.layer_height_mm;
    let bottom = s.bottom_layers as f64 * s.layer_height_mm;

    let shell = (area(stats.area_side) * wall + area(stats.area_up) * top + area(stats.area_down) * bottom)
        .min(volume)
        .max(0.0);
    let infill = (volume - shell) * (s.infill_percent.clamp(0.0, 100.0) / 100.0);
    let overlap = shell * s.line_overlap_percent.max(0.0) / 100.0;

    // Offsetting a convex outline of perimeter P by d adds P·d + π·d² of area.
    let perimeter = stats.footprint_perimeter * k;
    let h0 = s.first_layer_height_mm.max(0.0);
    let adhesion = match s.adhesion {
        Adhesion::None => 0.0,
        Adhesion::Brim => {
            let w = s.brim_width_mm.max(0.0);
            (perimeter * w + PI * w * w) * h0
        }
        Adhesion::Skirt if perimeter > 0.0 => {
            (perimeter + 2.0 * PI * SKIRT_GAP_MM) * s.nozzle_diameter_mm * h0 * SKIRT_LINES
        }
        Adhesion::Skirt => 0.0,
    };

    let material = (shell + infill + overlap + adhesion) * s.calibration_factor.max(0.0);
    Estimate {
        geometric_volume_mm3: volume,
        shell_volume_mm3: shell,
        infill_volume_mm3: infill,
        overlap_volume_mm3: overlap,
        adhesion_volume_mm3: adhesion,
        material_volume_mm3: material,
        weight_g: material / 1000.0 * density,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::cube;

    fn bare() -> PrintSettings {
        PrintSettings { line_overlap_percent: 0.0, adhesion: Adhesion::None, ..Default::default() }
    }

    #[test]
    fn solid_infill_equals_full_volume() {
        let st = cube(20.0, 20.0, 20.0).stats();
        let s = PrintSettings { infill_percent: 100.0, ..bare() };
        let e = estimate(&st, &s, 1.24);
        assert!((e.material_volume_mm3 - 8000.0).abs() < 1e-6);
        assert!((e.weight_g - 9.92).abs() < 1e-9);
    }

    #[test]
    fn hollow_is_less_than_solid() {
        let st = cube(20.0, 20.0, 20.0).stats();
        let e = estimate(&st, &bare(), 1.24);
        assert!(e.material_volume_mm3 < e.geometric_volume_mm3);
        assert!(e.shell_volume_mm3 > 0.0);
    }

    #[test]
    fn scale_is_cubic() {
        let st = cube(10.0, 10.0, 10.0).stats();
        let s = PrintSettings { scale: 2.0, ..bare() };
        assert!((estimate(&st, &s, 1.0).geometric_volume_mm3 - 8000.0).abs() < 1e-6);
    }

    #[test]
    fn brim_follows_footprint() {
        let st = cube(10.0, 10.0, 10.0).stats(); // footprint perimeter 40 mm
        let e = estimate(&st, &PrintSettings::default(), 1.24);
        let expected = (40.0 * 8.0 + PI * 64.0) * 0.3;
        assert!((e.adhesion_volume_mm3 - expected).abs() < 1e-6);
    }
}
