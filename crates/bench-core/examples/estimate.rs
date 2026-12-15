//! Estimate filament for STL files with default print settings (PLA, 1.24 g/cm³).
//!
//!   cargo run --release -p bench-core --example estimate -- part.stl [more.stl ...]
//!
//! Use it to compare Bench against a slicer when tuning the estimator.

use bench_core::estimate::{estimate, PrintSettings};
use bench_core::stl;

fn main() {
    let s = PrintSettings::default();
    for path in std::env::args().skip(1) {
        let mesh = stl::parse(&std::fs::read(&path).expect("read")).expect("parse");
        let st = mesh.stats();
        let e = estimate(&st, &s, 1.24);
        println!(
            "{path}\n  volume {:.1} cm³ | footprint P {:.1} mm A {:.1} mm²\n  shell {:.0} infill {:.0} overlap {:.0} brim {:.0} mm³ → {:.2} g",
            st.volume / 1000.0,
            st.footprint_perimeter,
            st.footprint_area,
            e.shell_volume_mm3,
            e.infill_volume_mm3,
            e.overlap_volume_mm3,
            e.adhesion_volume_mm3,
            e.weight_g
        );
    }
}
