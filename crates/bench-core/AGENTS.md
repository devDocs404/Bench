# crates/bench-core/ (UI-free core library)
Modules: `stl` (parse), `mesh` (stats), `thickness` (walls), `estimate` (filament/time), `analysis`, `cache` (blake3, content-addressed), `db` (SQLite), `slicer` (G-code/3MF), `pandora` (Turso client), `summary`, `model`.
- No Tauri, UI or `println!` here. Errors go through `crate::Error` / `Result`.
- Types crossing to the UI: `#[serde(rename_all = "camelCase")]`, mirrored by hand in `ui/src/lib/api.ts`. Change both together.
- **DB migrations:** `MIGRATIONS` in `db.rs` is append-only. Add a new string at the end and never edit an old one (`PRAGMA user_version` tracks them). Keep `migrations_are_idempotent` passing.
- **Mesh stats:** if the `MeshStats` fields or the maths change, bump `STATS_VERSION` in `mesh.rs` (currently 3). Old cache entries are then re-analysed automatically.
- **Pandora writes:** BOMs only, one Hrana batch with BEGIN/COMMIT/ROLLBACK each. Built projects are read-only. Status moves only planned ↔ cancelled. Set `updated_at` explicitly. Stock rule: reserved = qty in planned projects; available = quantity − reserved.
- The estimator is calibrated against Cura (4.78 vs 4.9 g, 125.7 vs 125.3 g). Re-check those numbers if you change `estimate.rs`.
- Performance matters (8M triangles parse in ~85 ms). Don't add per-triangle allocations. Benchmark: `cargo run --release -p bench-core --example bench -- <big.stl>`.
- Tests are inline `#[cfg(test)]` in each module. Add one with every behaviour change; use `Db::open_in_memory()` and `tempfile`.
- `live_*` tests in `pandora.rs` are `#[ignore]` and **write to the real Pandora DB**. Never run `--ignored` or set `BENCH_PANDORA_*` without the user's OK.
