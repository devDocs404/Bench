# src-tauri/ (Tauri 2 shell: keep it thin)
- `lib.rs`: plugins (single-instance must stay first), DB health check, backup and restore at startup, `invoke_handler` list. `commands.rs`: the `#[tauri::command]` fns.
- **New command:** write the fn in `commands.rs`, add it to `generate_handler!` in `lib.rs`, add a typed wrapper in `ui/src/lib/api.ts`. A new plugin permission goes in `capabilities/default.json`.
- Commands are `async`, and blocking work goes in `spawn_blocking`. Mesh analysis runs on rayon, with one writer thread updating SQLite and emitting `file-updated` and `analysis-idle`. Don't write to the DB from rayon workers.
- Mesh bytes go to the viewer as `ipc::Response` (raw bytes), never JSON.
- `tauri.conf.json`: app id `dev.bench.desktop` (changing it moves the user's data folder, so never change it), updater endpoint + pubkey, and the version (set by the release script).
- Ignore `gen/` (generated) and `icons/` (regenerate with `npx tauri icon app-icon.png`).
