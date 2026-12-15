//! Analysis benchmark.
//!
//!   cargo run --release -p bench-core --example bench -- <file.stl> [more.stl ...]
//!   cargo run --release -p bench-core --example bench            # synthetic UV sphere
//!
//! Prints parse+stats time per file. Run on representative large meshes before
//! making performance claims (PRD §15).

use bench_core::mesh::Mesh;
use bench_core::stl;
use std::time::Instant;

fn uv_sphere(r: f32, seg: usize) -> Mesh {
    let p = |i: usize, j: usize| {
        let th = std::f32::consts::PI * i as f32 / seg as f32;
        let ph = 2.0 * std::f32::consts::PI * j as f32 / seg as f32;
        [r * th.sin() * ph.cos(), r * th.sin() * ph.sin(), r * th.cos()]
    };
    let mut positions = Vec::with_capacity(seg * seg * 18);
    for i in 0..seg {
        for j in 0..seg {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            for v in [a, b, c, a, c, d] {
                positions.extend_from_slice(&v);
            }
        }
    }
    Mesh { positions }
}

fn bench(label: &str, bytes: &[u8]) {
    let t0 = Instant::now();
    let hash = blake3::hash(bytes);
    let t1 = Instant::now();
    let mesh = stl::parse(bytes).expect("parse");
    let t2 = Instant::now();
    let s = mesh.stats();
    let t3 = Instant::now();
    println!(
        "{label}: {:.1} MB, {} tris | hash {:?} parse {:?} stats {:?} | vol {:.1} cm³, area {:.1} cm² [{}…]",
        bytes.len() as f64 / 1e6,
        s.triangles,
        t1 - t0,
        t2 - t1,
        t3 - t2,
        s.volume / 1000.0,
        s.surface_area / 100.0,
        &hash.to_hex()[..8],
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        for seg in [500, 1000, 2000] {
            let m = uv_sphere(50.0, seg);
            let expected = 4.0 / 3.0 * std::f64::consts::PI * 50f64.powi(3) / 1000.0;
            bench(&format!("sphere {seg}² (ideal {expected:.1} cm³)"), &stl::write_binary(&m));
        }
    }
    for path in args {
        bench(&path, &std::fs::read(&path).expect("read"));
    }
}
