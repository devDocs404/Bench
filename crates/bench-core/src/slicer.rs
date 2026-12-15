//! Reads print weight, filament length and print time from sliced files, so
//! quotes use the slicer's real numbers instead of an estimate.
//!
//! Supported:
//! - Cura G-code: `;TIME:`, `;Filament used: 1.23m` (header) and `;MESH:` object names.
//! - PrusaSlicer / OrcaSlicer / Bambu Studio G-code: `; filament used [g] =`,
//!   `; filament used [mm] =`, `; estimated printing time (normal mode) =` or
//!   `total estimated time:` (header or footer), object names from
//!   `; printing object`, `EXCLUDE_OBJECT_DEFINE NAME=` and `M486 A`.
//! - Sliced 3MF (`.gcode.3mf` from Bambu Studio / OrcaSlicer): `Metadata/slice_info.config`.

use crate::{Error, Result};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

/// Filament diameter used to turn length into volume when no weight is given.
pub const DEFAULT_DIAMETER_MM: f64 = 1.75;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SlicerReport {
    /// "Cura", "PrusaSlicer", "OrcaSlicer", "Bambu Studio" or "G-code".
    pub slicer: String,
    /// Filament weight, when the slicer reports it.
    pub grams: Option<f64>,
    /// Filament length in mm (used for weight when grams are missing).
    pub length_mm: Option<f64>,
    pub time_s: Option<f64>,
    pub diameter_mm: f64,
    /// Object name → number of copies on the plate.
    pub objects: BTreeMap<String, u32>,
}

impl SlicerReport {
    /// Weight in grams: the slicer's own figure, or length × cross-section × density.
    pub fn weight_g(&self, density: f64) -> Option<f64> {
        self.grams.or_else(|| {
            let r = self.diameter_mm / 2.0;
            self.length_mm.map(|l| l * std::f64::consts::PI * r * r * density / 1000.0)
        })
    }
}

pub fn parse_file(path: &Path) -> Result<SlicerReport> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let report = if name.ends_with(".3mf") {
        parse_3mf(File::open(path)?)?
    } else if name.ends_with(".gcode") || name.ends_with(".gco") || name.ends_with(".g") || name.ends_with(".bgcode") {
        if name.ends_with(".bgcode") {
            return Err(Error::Unsupported("binary G-code (.bgcode); export plain .gcode instead".into()));
        }
        parse_gcode(BufReader::new(File::open(path)?))?
    } else {
        return Err(Error::Unsupported(format!("{name}: not a G-code or sliced 3MF file")));
    };
    if report.grams.is_none() && report.length_mm.is_none() && report.time_s.is_none() {
        return Err(Error::Parse(format!(
            "{name}: no filament or time information found (save the G-code from the slicer app, not the bare engine)"
        )));
    }
    Ok(report)
}

/// "1d 2h 3m 4s", "2h 5m", "45m 10s" → seconds.
pub fn parse_duration(text: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut any = false;
    for tok in text.split_whitespace() {
        let (num, unit) = tok.split_at(tok.find(|c: char| c.is_alphabetic())?);
        let n: f64 = num.trim().parse().ok()?;
        total += n * match unit.trim_end_matches(',') {
            "d" => 86400.0,
            "h" => 3600.0,
            "m" | "min" => 60.0,
            "s" => 1.0,
            _ => return None,
        };
        any = true;
    }
    any.then_some(total)
}

/// Sums a comma-separated list of numbers ("12.3, 0.0" for multi-extruder).
fn sum_list(text: &str) -> Option<f64> {
    let vals: Vec<f64> = text.split(',').filter_map(|v| v.trim().parse::<f64>().ok()).collect();
    (!vals.is_empty()).then(|| vals.iter().sum())
}

fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let i = line.find(key)?;
    Some(line[i + key.len()..].trim_start_matches([' ', '=', ':']).trim())
}

/// Strips Cura's duplicate suffix: "Base.stl(1)" → "Base.stl".
fn base_object(name: &str) -> String {
    let n = name.trim().trim_matches('"');
    // CuraEngine on its own writes full paths; keep the file name.
    let n = n.rsplit(['\\', '/']).next().unwrap_or(n);
    match n.rfind('(') {
        Some(i) if n.ends_with(')') && n[i + 1..n.len() - 1].chars().all(|c| c.is_ascii_digit()) => n[..i].to_string(),
        _ => n.to_string(),
    }
}

pub fn parse_gcode(reader: impl BufRead) -> Result<SlicerReport> {
    let mut r = SlicerReport { slicer: "G-code".into(), diameter_mm: DEFAULT_DIAMETER_MM, ..Default::default() };
    // Every distinct object instance name, to count copies.
    let mut instances: BTreeMap<String, String> = BTreeMap::new();
    for line in reader.split(b'\n') {
        let line = line?;
        // Only comments and object markers matter; skip moves quickly.
        if !matches!(line.first(), Some(b';') | Some(b'E') | Some(b'M')) {
            continue;
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim_end();
        let lower = line.to_ascii_lowercase();

        if lower.contains("generated with cura") || lower.starts_with(";flavor:") && r.slicer == "G-code" {
            r.slicer = "Cura".into();
        } else if lower.contains("generated by prusaslicer") || lower.contains("generated by superslicer") {
            r.slicer = "PrusaSlicer".into();
        } else if lower.contains("generated by orcaslicer") {
            r.slicer = "OrcaSlicer".into();
        } else if lower.contains("bambustudio") && lower.starts_with("; ") && r.slicer == "G-code" {
            r.slicer = "Bambu Studio".into();
        }

        if let Some(v) = lower.strip_prefix(";time:") {
            // 6666 is CuraEngine's unfilled placeholder.
            r.time_s = r.time_s.or(v.trim().parse().ok().filter(|t: &f64| *t > 0.0 && *t != 6666.0));
        } else if let Some(v) = lower.strip_prefix(";filament used:") {
            // Cura: "1.2345m" or "1.2m, 0m".
            let mm: f64 = v.split(',').filter_map(|x| x.trim().trim_end_matches('m').parse::<f64>().ok()).sum();
            // CuraEngine alone leaves "0m"; only the Cura app fills in the real length.
            r.length_mm = (mm > 0.0).then_some(mm * 1000.0);
        } else if let Some(v) = lower.strip_prefix(";mesh:") {
            if v != "nonmesh" {
                let raw = line[6..].trim().to_string();
                instances.insert(raw.clone(), base_object(&raw));
            }
        } else if lower.starts_with("; total filament used [g]") || lower.starts_with("; filament used [g]") {
            if let Some(g) = after(line, "]").and_then(sum_list) {
                // "total" wins over the per-extruder list.
                if lower.contains("total") || r.grams.is_none() {
                    r.grams = Some(g);
                }
            }
        } else if lower.starts_with("; filament used [mm]") {
            r.length_mm = after(line, "]").and_then(sum_list).or(r.length_mm);
        } else if lower.starts_with("; filament_diameter") {
            if let Some(d) = after(line, "filament_diameter").and_then(|v| v.split(',').next()?.trim().parse().ok()) {
                r.diameter_mm = d;
            }
        } else if lower.starts_with("; estimated printing time (normal mode)") {
            r.time_s = after(line, ")").and_then(parse_duration).or(r.time_s);
        } else if let Some(i) = lower.find("total estimated time:") {
            // Orca/Bambu: "; model printing time: 1h 2m; total estimated time: 1h 5m"
            let v = &line[i + "total estimated time:".len()..];
            r.time_s = parse_duration(v.split(';').next().unwrap_or(v)).or(r.time_s);
        } else if let Some(v) = lower.strip_prefix("; printing object ") {
            let raw = line[line.len() - v.len()..].trim().to_string();
            instances.insert(raw.clone(), base_object(&raw));
        } else if lower.starts_with("exclude_object_define") {
            if let Some(n) = after(line, "NAME=").or_else(|| after(line, "name=")) {
                let raw = n.split_whitespace().next().unwrap_or(n).to_string();
                instances.insert(raw.clone(), base_object(&raw));
            }
        } else if lower.starts_with("m486 a") {
            let raw = line[6..].trim().trim_matches('"').to_string();
            instances.insert(raw.clone(), base_object(&raw));
        }
    }
    for base in instances.into_values() {
        *r.objects.entry(base).or_default() += 1;
    }
    Ok(r)
}

/// Reads the first plate's stats from a sliced 3MF (Bambu Studio / OrcaSlicer).
pub fn parse_3mf(file: impl Read + std::io::Seek) -> Result<SlicerReport> {
    let mut zip = zip::ZipArchive::new(file).map_err(|e| Error::Parse(format!("not a valid 3MF: {e}")))?;
    let mut xml = String::new();
    match zip.by_name("Metadata/slice_info.config") {
        Ok(mut f) => {
            f.read_to_string(&mut xml)?;
        }
        Err(_) => {
            return Err(Error::Parse(
                "this 3MF is a project, not a sliced plate. From Cura save the G-code; from Bambu/Orca export the plate (.gcode.3mf)".into(),
            ))
        }
    }
    let mut r = SlicerReport { slicer: "Bambu Studio".into(), diameter_mm: DEFAULT_DIAMETER_MM, ..Default::default() };
    if xml.contains("OrcaSlicer") {
        r.slicer = "OrcaSlicer".into();
    }
    // Tiny tag scanner: <metadata key="prediction" value="3600"/>, <object name="Base.stl" .../>,
    // <filament ... used_g="12.3" used_m="4.1"/>. Sums across plates.
    let attr = |tag: &str, name: &str| -> Option<String> {
        let key = format!("{name}=\"");
        let i = tag.find(&key)? + key.len();
        Some(tag[i..i + tag[i..].find('"')?].to_string())
    };
    let (mut grams, mut secs, mut used_g, mut used_m) = (0.0, 0.0, 0.0, 0.0);
    let (mut has_g, mut has_t) = (false, false);
    for tag in xml.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap_or("");
        if tag.starts_with("metadata") {
            let num = attr(tag, "value").and_then(|v| v.parse::<f64>().ok());
            match attr(tag, "key").as_deref() {
                Some("weight") => {
                    if let Some(v) = num {
                        grams += v;
                        has_g = true;
                    }
                }
                Some("prediction") => {
                    if let Some(v) = num {
                        secs += v;
                        has_t = true;
                    }
                }
                _ => {}
            }
        } else if tag.starts_with("object ") {
            if let Some(n) = attr(tag, "name") {
                *r.objects.entry(base_object(&n)).or_default() += 1;
            }
        } else if tag.starts_with("filament ") {
            used_g += attr(tag, "used_g").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
            used_m += attr(tag, "used_m").and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        }
    }
    r.grams = if has_g { Some(grams) } else { (used_g > 0.0).then_some(used_g) };
    r.length_mm = (used_m > 0.0).then_some(used_m * 1000.0);
    r.time_s = has_t.then_some(secs);
    Ok(r)
}

// ---------------------------------------------------------------- matching

/// Normalised stem for matching: "CFFFP_BSH-010A_Base.gcode" → "cfffp_bsh-010a_base".
pub fn stem(name: &str) -> String {
    let mut n = name.trim().to_lowercase();
    for ext in [".gcode.3mf", ".3mf", ".gcode", ".gco", ".stl", ".obj", ".step", ".stp"] {
        if let Some(s) = n.strip_suffix(ext) {
            n = s.to_string();
            break;
        }
    }
    n
}

/// One model receiving (part of) a slicer file's weight and time.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Assignment {
    pub file_id: i64,
    /// Share of the plate's material/time for ONE copy of this model.
    pub share: f64,
    pub copies: u32,
}

/// Matches a slicer report to project models `(id, file name, estimated grams)`.
///
/// Object names win (a plate with several models is split by estimated weight);
/// otherwise the slicer file name must contain exactly one model's name.
pub fn match_models(report: &SlicerReport, slicer_file: &str, models: &[(i64, String, f64)]) -> Vec<Assignment> {
    let mut hits: Vec<(i64, u32, f64)> = Vec::new();
    for (obj, copies) in &report.objects {
        let o = stem(obj);
        let found: Vec<_> = models.iter().filter(|(_, name, _)| stem(name) == o).collect();
        if let [(id, _, est)] = found.as_slice() {
            match hits.iter_mut().find(|h| h.0 == *id) {
                Some(h) => h.1 += copies,
                None => hits.push((*id, *copies, *est)),
            }
        }
    }
    if hits.is_empty() {
        let s = stem(slicer_file);
        let found: Vec<_> = models.iter().filter(|(_, name, _)| !stem(name).is_empty() && s.contains(&stem(name))).collect();
        // Prefer the longest name when one model's name contains another's ("Base" vs "Base_v2").
        let best = found.iter().max_by_key(|(_, n, _)| stem(n).len());
        if let Some((id, name, est)) = best {
            let longest = stem(name).len();
            if found.iter().filter(|(_, n, _)| stem(n).len() == longest).count() == 1 {
                hits.push((*id, 1, *est));
            }
        }
    }
    let total: f64 = hits.iter().map(|(_, c, est)| est.max(0.0) * *c as f64).sum();
    hits.iter()
        .map(|&(id, copies, est)| {
            let share = if hits.len() == 1 {
                1.0 / copies as f64
            } else if total > 0.0 {
                est.max(0.0) / total
            } else {
                1.0 / hits.iter().map(|h| h.1 as f64).sum::<f64>()
            };
            Assignment { file_id: id, share, copies }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CURA: &str = ";FLAVOR:Marlin\n;TIME:4321\n;Filament used: 10.5m\n;Layer height: 0.2\n;Generated with Cura_SteamEngine 5.13.0\nG28\n;MESH:BSH-010A_Base.stl\nG1 X1 E1\n;MESH:NONMESH\n;MESH:BSH-010A_Base.stl(1)\n;MESH:Cap.stl\n";

    #[test]
    fn cura_header_and_meshes() {
        let r = parse_gcode(CURA.as_bytes()).unwrap();
        assert_eq!(r.slicer, "Cura");
        assert_eq!(r.time_s, Some(4321.0));
        assert_eq!(r.length_mm, Some(10500.0));
        assert_eq!(r.grams, None);
        assert_eq!(r.objects.get("BSH-010A_Base.stl"), Some(&2));
        assert_eq!(r.objects.get("Cap.stl"), Some(&1));
        assert_eq!(base_object(r"C:\models\Cap.stl"), "Cap.stl");
        // 10.5 m of 1.75 mm PLA ≈ 31.2 g
        let g = r.weight_g(1.24).unwrap();
        assert!((g - 31.31).abs() < 0.1, "{g}");
    }

    #[test]
    fn prusa_orca_footer() {
        let g = "; generated by PrusaSlicer 2.8.0\nG1 X0\n; printing object Base.stl id:0 copy 0\n; filament used [mm] = 1234.5\n; filament used [g] = 3.70\n; estimated printing time (normal mode) = 1h 2m 3s\n; filament_diameter = 1.75\n";
        let r = parse_gcode(g.as_bytes()).unwrap();
        assert_eq!(r.slicer, "PrusaSlicer");
        assert_eq!(r.grams, Some(3.70));
        assert_eq!(r.time_s, Some(3723.0));
        let o = "; generated by OrcaSlicer 2.2\n; model printing time: 50m 2s; total estimated time: 55m 10s\n; total filament used [g] = 12.34\n; filament used [g] = 12.34, 0.00\nEXCLUDE_OBJECT_DEFINE NAME=Head.stl_id_0_copy_0 CENTER=1,2\n";
        let r = parse_gcode(o.as_bytes()).unwrap();
        assert_eq!((r.slicer.as_str(), r.grams, r.time_s), ("OrcaSlicer", Some(12.34), Some(3310.0)));
    }

    #[test]
    fn bare_cura_engine_placeholders_are_ignored() {
        let g = ";FLAVOR:Marlin\n;TIME:6666\n;Filament used: 0m\n;MESH:C:\\x\\Cart.stl\n";
        let r = parse_gcode(g.as_bytes()).unwrap();
        assert_eq!((r.time_s, r.length_mm, r.grams), (None, None, None));
        assert_eq!(r.objects.get("Cart.stl"), Some(&1));
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1d 2h 3m 4s"), Some(93784.0));
        assert_eq!(parse_duration("45m"), Some(2700.0));
        assert_eq!(parse_duration("soon"), None);
    }

    #[test]
    fn sliced_3mf() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("Metadata/slice_info.config", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(br#"<config><plate><metadata key="prediction" value="5400"/><metadata key="weight" value="42.50"/><object identify_id="1" name="Head.stl" skipped="false"/><filament id="1" used_m="14.2" used_g="42.50"/></plate></config>"#).unwrap();
            z.finish().unwrap();
        }
        buf.set_position(0);
        let r = parse_3mf(buf).unwrap();
        assert_eq!((r.grams, r.time_s, r.length_mm), (Some(42.5), Some(5400.0), Some(14200.0)));
        assert_eq!(r.objects.get("Head.stl"), Some(&1));
    }

    #[test]
    fn matching_by_objects_and_name() {
        let models = vec![(1, "BSH-010A_Base.stl".to_string(), 30.0), (2, "Cap.stl".to_string(), 10.0), (3, "Head.stl".into(), 60.0)];
        let r = parse_gcode(CURA.as_bytes()).unwrap();
        let a = match_models(&r, "plate.gcode", &models);
        // 2 × Base (30 g) + 1 × Cap (10 g) = 70 g of estimate.
        assert_eq!(a.len(), 2);
        let base = a.iter().find(|x| x.file_id == 1).unwrap();
        assert_eq!(base.copies, 2);
        assert!((base.share - 30.0 / 70.0).abs() < 1e-9);

        let none = SlicerReport::default();
        assert_eq!(match_models(&none, "CFFFP_Head.gcode", &models), vec![Assignment { file_id: 3, share: 1.0, copies: 1 }]);
        assert!(match_models(&none, "random.gcode", &models).is_empty());
    }
}
