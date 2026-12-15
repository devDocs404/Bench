//! Content-addressed geometry cache: `<blake3>.mesh` (LE f32 triangle soup) and
//! `<blake3>.json` (MeshStats). Identical files share one entry across projects.

use crate::mesh::{Mesh, MeshStats, STATS_VERSION};
use crate::Result;
use std::fs;
use std::path::{Path, PathBuf};

/// True for a cache key as made by `analyze_file` (64 lowercase hex chars). Keys that
/// come from the UI are checked with this so they can't name a path outside the cache.
pub fn is_valid_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod hash_tests {
    use super::is_valid_hash;

    #[test]
    fn hash_keys_are_checked() {
        assert!(is_valid_hash(&"ab12".repeat(16)));
        assert!(is_valid_hash(blake3::hash(b"x").to_hex().as_str()));
        assert!(!is_valid_hash("../forma"));
        assert!(!is_valid_hash(&"AB12".repeat(16)));
        assert!(!is_valid_hash(&format!("{}..", "a".repeat(62))));
    }
}

#[derive(Debug, Clone)]
pub struct GeometryCache {
    dir: PathBuf,
}

impl GeometryCache {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    fn mesh_path(&self, hash: &str) -> PathBuf {
        self.dir.join(format!("{hash}.mesh"))
    }
    fn stats_path(&self, hash: &str) -> PathBuf {
        self.dir.join(format!("{hash}.json"))
    }

    pub fn load_stats(&self, hash: &str) -> Option<MeshStats> {
        if !self.mesh_path(hash).exists() {
            return None;
        }
        let bytes = fs::read(self.stats_path(hash)).ok()?;
        let stats: MeshStats = serde_json::from_slice(&bytes).ok()?;
        // Stats from an older Forma lack newer fields: treat as a miss so they are recomputed.
        (stats.version == STATS_VERSION).then_some(stats)
    }

    pub fn load_mesh_bytes(&self, hash: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.mesh_path(hash))?)
    }

    /// Per-triangle wall thickness (LE f32, `-1` = not measured), computed on first use
    /// from the cached mesh and kept as `<blake3>.thick`.
    pub fn thickness_bytes(&self, hash: &str, inverted: bool) -> Result<Vec<u8>> {
        let path = self.dir.join(format!("{hash}.thick"));
        if let Ok(b) = fs::read(&path) {
            return Ok(b);
        }
        let mesh_path = self.mesh_path(hash);
        let size = fs::metadata(&mesh_path)?.len();
        let _permit = crate::memgate::acquire(size);
        // Another request may have built it while this one waited.
        if let Ok(b) = fs::read(&path) {
            return Ok(b);
        }
        let positions: Vec<f32> = {
            let raw = fs::read(&mesh_path)?;
            raw.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
        };
        let out: Vec<u8> = crate::thickness::per_triangle(&positions, inverted)
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        write_atomic(&path, &out)?;
        Ok(out)
    }

    pub fn store(&self, hash: &str, mesh: &Mesh, stats: &MeshStats) -> Result<()> {
        write_atomic(&self.mesh_path(hash), &mesh.to_le_bytes())?;
        write_atomic(&self.stats_path(hash), &serde_json::to_vec(stats)?)?;
        Ok(())
    }
}

/// Write to a temp file then rename, so a crash never leaves a half-written cache entry.
fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)?;
    Ok(())
}
