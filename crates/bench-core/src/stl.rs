//! STL reader (binary and ASCII). Hand-written: it is small, fast and dependency-free.

use crate::mesh::Mesh;
use crate::{Error, Result};

pub fn parse(bytes: &[u8]) -> Result<Mesh> {
    if bytes.len() >= 84 {
        let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as u64;
        let expected = 84 + 50 * n;
        // Exact size match is the reliable binary test; many binary files also start with "solid".
        if expected == bytes.len() as u64 {
            return parse_binary(bytes, n as usize);
        }
        if !starts_with_solid(bytes) && expected <= bytes.len() as u64 && n > 0 {
            // Binary with trailing junk.
            return parse_binary(bytes, n as usize);
        }
    }
    if starts_with_solid(bytes) {
        return parse_ascii(bytes);
    }
    Err(Error::Parse("not a valid STL file".into()))
}

fn starts_with_solid(bytes: &[u8]) -> bool {
    let trimmed = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|i| &bytes[i..])
        .unwrap_or(&[]);
    trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case(b"solid")
}

fn parse_binary(bytes: &[u8], n: usize) -> Result<Mesh> {
    let mut positions = Vec::with_capacity(n * 9);
    for i in 0..n {
        let off = 84 + i * 50 + 12; // skip the stored normal, it is recomputed
        let rec = &bytes[off..off + 36];
        for c in rec.chunks_exact(4) {
            let f = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            if !f.is_finite() {
                return Err(Error::Parse(format!("non-finite coordinate in triangle {i}")));
            }
            positions.push(f);
        }
    }
    Ok(Mesh { positions })
}

fn parse_ascii(bytes: &[u8]) -> Result<Mesh> {
    let text = String::from_utf8_lossy(bytes);
    let mut positions = Vec::new();
    let mut it = text.split_ascii_whitespace();
    while let Some(tok) = it.next() {
        if tok.eq_ignore_ascii_case("vertex") {
            for _ in 0..3 {
                let s = it
                    .next()
                    .ok_or_else(|| Error::Parse("truncated vertex".into()))?;
                let f: f32 = s
                    .parse()
                    .map_err(|_| Error::Parse(format!("bad number '{s}'")))?;
                positions.push(f);
            }
        }
    }
    if positions.is_empty() || positions.len() % 9 != 0 {
        return Err(Error::Parse("ASCII STL has no complete triangles".into()));
    }
    Ok(Mesh { positions })
}

/// Binary STL writer, used by tests and future export.
pub fn write_binary(mesh: &Mesh) -> Vec<u8> {
    let n = mesh.triangle_count();
    let mut out = vec![0u8; 80];
    out.extend_from_slice(&(n as u32).to_le_bytes());
    for t in mesh.positions.chunks_exact(9) {
        out.extend_from_slice(&[0u8; 12]);
        for f in t {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&[0u8; 2]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::cube;

    #[test]
    fn binary_roundtrip() {
        let m = cube(1.0, 2.0, 3.0);
        let parsed = parse(&write_binary(&m)).unwrap();
        assert_eq!(parsed.positions, m.positions);
    }

    #[test]
    fn binary_with_solid_header() {
        let m = cube(1.0, 1.0, 1.0);
        let mut b = write_binary(&m);
        b[..5].copy_from_slice(b"solid");
        assert_eq!(parse(&b).unwrap().triangle_count(), 12);
    }

    #[test]
    fn ascii() {
        let src = "solid t\n facet normal 0 0 1\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 0 1 0\n  endloop\n endfacet\nendsolid t\n";
        let m = parse(src.as_bytes()).unwrap();
        assert_eq!(m.triangle_count(), 1);
        assert_eq!(m.positions[3], 1.0);
    }

    #[test]
    fn garbage() {
        assert!(parse(b"hello").is_err());
    }
}
