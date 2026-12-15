# AGENTS.md (root)

Bench: offline-first Windows desktop app for 3D-print cost quotes and the Pandora electronics inventory. Tauri 2 shell, Rust core (`crates/bench-core`), Svelte 5 + three.js UI (`ui/`). v0.2.2. All money is in ₹.
Product detail (estimation formula, slicer parsing, data paths, Pandora): `README.md`. Open only the section you need.

## Token rules
- Read the AGENTS.md for the folder you work in; don't open the others.
- Never read or list: `node_modules/`, `target/`, `dist/`, `src-tauri/gen/`, `src-tauri/icons/`, `Cargo.lock`, `package-lock.json`, `*.png`.
- Find code with grep (`rg -n`), then read the matching lines only. Big files: `ui/src/views/project/Models.svelte`, `crates/bench-core/src/pandora.rs`, `db.rs`, `src-tauri/src/commands.rs`, `ui/src/lib/BomEditor.svelte`.

## Commands
```powershell
npm run tauri dev            # run the app
npm run check                # svelte-check (CI fails on errors)
cargo test -p bench-core     # core tests (CI runs with --locked)
```
Before saying a change is done: run `npm run check` and `cargo test -p bench-core`.

## Global rules
- Layering: heavy or stateful logic goes in `bench-core` (no UI or Tauri code). `src-tauri` stays a thin command layer. `ui` calls only through `ui/src/lib/api.ts`.
- User data is precious: never delete source files (removing only drops records). Never delete or overwrite `bench.db` or `bench.backup.db`; a damaged DB is set aside and restored from backup.
- Pandora (shared Turso DB) writes are limited to BOMs and must follow its rules (`crates/bench-core/AGENTS.md`).
- Versions live in 3 files; change them only with `npm run release -- X.Y.Z` (see `scripts/AGENTS.md`).
- The updater signing key is never committed and never printed. The public key is in `tauri.conf.json`.
- Commit, tag or push only when asked.
