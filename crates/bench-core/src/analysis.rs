//! Turning a file on disk into cached geometry + stats. Safe to call from any thread.

use crate::cache::GeometryCache;
use crate::mesh::MeshStats;
use crate::model::{format_of, PLANNED_EXTENSIONS};
use crate::{stl, Error, Result};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct Analysis {
    pub hash: String,
    pub stats: MeshStats,
    pub size_bytes: i64,
    pub mtime_ms: i64,
}

/// Size and modification time, used to detect changed files without hashing.
pub fn file_fingerprint(path: &Path) -> Result<(i64, i64)> {
    let meta = std::fs::metadata(path)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    Ok((meta.len() as i64, mtime))
}

pub fn analyze_file(path: &Path, cache: &GeometryCache) -> Result<Analysis> {
    let format = format_of(path);
    if format != "stl" {
        return Err(if PLANNED_EXTENSIONS.contains(&format.as_str()) {
            Error::Unsupported(format!(".{format} support is planned for a later release"))
        } else {
            Error::Unsupported(format!("unknown file type '.{format}'"))
        });
    }

    let (size_bytes, mtime_ms) = file_fingerprint(path)?;
    // Parsing and the wall check need several times the file size: cap how many run at once.
    let _permit = crate::memgate::acquire(size_bytes as u64);
    let bytes = std::fs::read(path)?;
    let hash = blake3::hash(&bytes).to_hex().to_string();

    if let Some(stats) = cache.load_stats(&hash) {
        return Ok(Analysis { hash, stats, size_bytes, mtime_ms });
    }

    let mesh = stl::parse(&bytes)?;
    drop(bytes);
    let stats = mesh.stats();
    cache.store(&hash, &mesh, &stats)?;
    Ok(Analysis { hash, stats, size_bytes, mtime_ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::cube;

    #[test]
    fn analyze_and_hit_cache() {
        let dir = tempfile::tempdir().unwrap();
        let cache = GeometryCache::new(dir.path().join("cache")).unwrap();
        let file = dir.path().join("cube.stl");
        std::fs::write(&file, stl::write_binary(&cube(10.0, 10.0, 10.0))).unwrap();

        let a = analyze_file(&file, &cache).unwrap();
        assert!((a.stats.volume - 1000.0).abs() < 1e-6);
        let b = analyze_file(&file, &cache).unwrap();
        assert_eq!(a.hash, b.hash);
        assert_eq!(cache.load_mesh_bytes(&a.hash).unwrap().len(), 12 * 9 * 4);
    }

    #[test]
    fn planned_format_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let cache = GeometryCache::new(dir.path()).unwrap();
        let err = analyze_file(&dir.path().join("x.obj"), &cache).unwrap_err();
        assert!(err.to_string().contains("planned"));
    }
}
