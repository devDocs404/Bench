<div align="center">

<img src="src-tauri/icons/128x128.png" width="96" alt="Bench icon">

# Bench

Lightweight, offline-first 3D print cost manager and electronics inventory hub. Tauri 2 + Rust core + Svelte/three.js.

</div>

- **Prints:** projects of STL files, a filament estimate tuned against Cura, supplier rates in ₹ (₹/g per material), and real weight and print time read from slicer files (Cura, PrusaSlicer, OrcaSlicer, Bambu Studio).
- **Quotes:** supplier or own-printer pricing (filament + machine time), labour, fixed costs, the electronics BOM, units and margin, exported as a customer PDF.
- **Inventory:** the Pandora parts inventory (Turso): parts, stock, low stock, and a BOM editor. Create BOMs, add parts from stock, or import a KiCad / EasyEDA CSV; BOMs save straight back to Pandora. A print project can create or link a BOM, so one build shows printed parts and electronics cost together.

## Run

```powershell
npm install
npm run tauri dev      # dev window with hot reload
npm run tauri build    # installer in target/release/bundle
```

Prerequisites: Rust (stable), Node 20+, WebView2 (bundled with Windows 11).

## Releases

GitHub Actions builds the Windows installers (`.github/workflows/release.yml`) when a version tag is pushed:

```powershell
npm run release -- 0.2.0   # sets the version in package.json, Cargo.toml, tauri.conf.json; commits; tags v0.2.0
git push --follow-tags     # builds on GitHub and creates a draft release with the installers
```

Open the draft release on GitHub, check it, and publish. The workflow type-checks the UI and runs the core tests first, and fails if the tag and the file versions disagree. It can also be started by hand from the Actions tab.

### In-app updates

Installed copies check `https://github.com/devDocs404/Bench/releases/latest/download/latest.json` a few seconds after start-up (and from Settings → Updates), then download, verify and install the update and restart. This needs:

- the repository (or at least its releases) to be **public**, so the app can download without signing in;
- the GitHub secret `TAURI_SIGNING_PRIVATE_KEY`, holding the private key from `C:\Users\shaik\.tauri\forma-updater.key`. CI signs the update bundles with it and uploads `latest.json` to the release. The matching public key is in `src-tauri/tauri.conf.json`.

**Back up `forma-updater.key`.** Installed copies only accept updates signed with it. If it's lost, every user has to reinstall by hand once.

Signing is switched on only in CI (`--config` in the workflow), so a local `npx tauri build` needs no key.

## CAD files

STEP, 3MF, SCAD, IGES, F3D and FCStd files can be added to a project like STL files. They're listed under **CAD files** above the models, aren't analysed or priced, and **Open in CAD** opens them in the program Windows associates with the file type. A sliced `.gcode.3mf` is still treated as a slicer file.

## Slicer files and quotes

Drop G-code or a sliced 3MF onto a project (or use **Slicer files**, or the layers button on a model row). Bench reads:

| Slicer | Weight | Time | Objects |
|---|---|---|---|
| Cura | `;Filament used: 1.23m` → grams via the model's material density | `;TIME:` | `;MESH:` |
| PrusaSlicer / OrcaSlicer / Bambu G-code | `; filament used [g]` (or `[mm]`) | `estimated printing time (normal mode)` / `total estimated time` | `; printing object`, `EXCLUDE_OBJECT_DEFINE`, `M486` |
| Bambu / Orca `.gcode.3mf` | `Metadata/slice_info.config` weight | prediction | `<object name>` |

Files are matched to models by the object names inside them, or else by file name (`CE3E3V2_Base.gcode` → `Base.stl`). A plate holding several models is split between them in proportion to their estimated weight, and copies of one model are divided out, so values are always per copy. Files that match nothing open a small dialog to pick the model.

The Cost tab turns this into a quote: printed parts at supplier ₹/g, or own printer (spool cost + print hours × machine ₹/h), plus labour per unit, fixed cost per job and the linked BOM, times units, plus margin. Models without a slicer time use material volume ÷ average flow (default 3 mm³/s; the Cost tab offers the flow measured from your slicer files). **Export PDF** prints a customer quotation (margin folded into the line prices) through the Windows print dialog; choose *Save as PDF*. Rates, margin and your details can be saved as defaults for new projects.

## Layout

| Path | What |
|---|---|
| `crates/bench-core` | Everything heavy and stateful, UI-free: STL parser, mesh stats (volume, area, bbox), print estimator, content-addressed geometry cache, SQLite store + migrations, summaries |
| `src-tauri` | Thin command layer. Background analysis on rayon; one writer thread updates SQLite and emits `file-updated` |
| `ui` | Svelte 5 frontend. `lib/viewer.ts` is the three.js viewer (render-on-demand, Z-up) |
| `app-icon.png` | Source icon; regenerate the set with `npx tauri icon app-icon.png` |

## Data

`%APPDATA%\dev.bench.desktop\`: `bench.db` (SQLite, WAL), `bench.backup.db` (snapshot taken at every launch), `cache\<blake3>.mesh|.json` (parsed geometry + stats, shared across projects). On first launch, Bench automatically copies any existing data from `%APPDATA%\dev.forma.desktop\` non-destructively.

Removing a file or project only removes records. Source files are never deleted.

## Estimation model

`material = min(V, A_side·walls·nozzle + A_up·top·layer + A_down·bottom·layer) + (V − shell)·infill + shell·overlap% + brim`, then × calibration × density.
`A_up/A_down/A_side` are projected areas from triangle normals. The brim is `(P·w + π·w²)·h₀` around the convex hull of the bed footprint. Defaults follow Cura (20 % infill, 2 walls, 4/4 layers, 8 mm brim, 0.3 mm first layer, 3.5 % overlap). Checked against Cura: 4.78 g vs 4.9 g, and 125.7 g vs 125.3 g. A slicer weight entered per model overrides the estimate in quotes.

## Pandora

Settings → Pandora: the Turso URL plus a token (`turso db tokens create <db>`; a `--read-only` token is enough for viewing). One HTTPS request (`/v2/pipeline`) reads parts, supplier links, projects, BOM lines and remembered BOM matches. Reserved and available stock follow Pandora's rules. The last snapshot is kept locally for offline use.

BOM edits follow Pandora's own rules and run as one transaction each (a Hrana batch with BEGIN/COMMIT/ROLLBACK): built projects are read-only, status only moves planned ↔ cancelled (building, which deducts stock, stays in Pandora), and `updated_at` is set explicitly. BOM import groups lines by value + package and matches them in Pandora's order (remembered match → supplier part number → normalised value + package → name), then remembers confirmed matches in `bom_match`, so imports in Bench and Pandora teach each other.

## Tests and benchmarks

```powershell
cargo test -p bench-core
cargo run --release -p bench-core --example bench -- path\to\big.stl
npm run check
```

Baseline (synthetic sphere, release): 8M triangles / 400 MB takes about 90 ms to hash, 85 ms to parse and 1.0 s for stats. Counting unique vertices accounts for most of that time and is the first thing to optimise.

## UI

Two sections with sub-tabs: **Prints** (Projects · Materials & rates) and **Inventory** (Parts · BOMs · Low stock). A project has Models · BOM · Cost tabs. Ctrl+K searches everything. The design follows Pandora's Geist language. All amounts are in ₹.
