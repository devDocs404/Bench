use crate::AppState;
use forma_core::analysis::{analyze_file, file_fingerprint};
use forma_core::cache::GeometryCache;
use forma_core::db::Db;
use forma_core::estimate::PrintSettings;
use forma_core::model::{is_cad, is_importable, FileRecord, FileStatus, Material, Project};
use forma_core::mesh::STATS_VERSION;
use forma_core::pandora::{self, BomOp, Snapshot};
use forma_core::slicer::{self, Assignment, SlicerReport};
use forma_core::summary::{self, ProjectOverview, ProjectSummary};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use tauri::{ipc::Response, AppHandle, Emitter, State};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn with_db<T>(state: &AppState, f: impl FnOnce(&Db) -> forma_core::Result<T>) -> CmdResult<T> {
    let db = state.db.lock().map_err(err)?;
    f(&db).map_err(err)
}

// ---------- projects ----------

#[tauri::command]
pub async fn project_overviews(
    state: State<'_, AppState>,
    include_archived: bool,
) -> CmdResult<Vec<ProjectOverview>> {
    with_db(&state, |db| summary::project_overviews(db, include_archived))
}

#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>, include_archived: bool) -> CmdResult<Vec<Project>> {
    with_db(&state, |db| db.list_projects(include_archived))
}

#[tauri::command]
pub async fn create_project(state: State<'_, AppState>, name: String) -> CmdResult<Project> {
    with_db(&state, |db| db.create_project(name.trim()))
}

#[tauri::command]
pub async fn update_project(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    description: String,
    notes: String,
    archived: bool,
) -> CmdResult<Project> {
    with_db(&state, |db| db.update_project(id, name.trim(), &description, &notes, archived))
}

#[tauri::command]
pub async fn set_project_settings(
    state: State<'_, AppState>,
    id: i64,
    material_id: Option<i64>,
    settings: PrintSettings,
) -> CmdResult<Project> {
    with_db(&state, |db| db.set_project_settings(id, material_id, &settings))
}

/// Removes the project and its file associations. Source files are never deleted.
#[tauri::command]
pub async fn duplicate_project(
    state: State<'_, AppState>,
    id: i64,
    name: String,
    as_template: bool,
) -> CmdResult<Project> {
    let mut db = state.db.lock().map_err(err)?;
    db.duplicate_project(id, name.trim(), as_template).map_err(err)
}

#[tauri::command]
pub async fn set_project_template(state: State<'_, AppState>, id: i64, is_template: bool) -> CmdResult<()> {
    with_db(&state, |db| db.set_project_template(id, is_template))
}

#[tauri::command]
pub async fn delete_project(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    with_db(&state, |db| db.delete_project(id))
}

#[tauri::command]
pub async fn project_summary(state: State<'_, AppState>, id: i64) -> CmdResult<ProjectSummary> {
    with_db(&state, |db| summary::project_summary(db, id))
}

// ---------- files ----------

/// Expands folders recursively into supported files; plain files are kept as given
/// (an unsupported format gets an error record so the user sees why).
fn expand_paths(paths: &[String]) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if is_importable(&p) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for p in paths {
        let p = PathBuf::from(p);
        if p.is_dir() {
            walk(&p, &mut out);
        } else {
            out.push(p);
        }
    }
    out
}

/// Analyses files on the rayon pool; a single thread writes results and notifies the UI.
pub fn spawn_analysis(app: AppHandle, db: Arc<Mutex<Db>>, cache: GeometryCache, jobs: Vec<(i64, PathBuf)>) {
    if jobs.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let (tx, rx) = mpsc::channel();
        rayon::spawn(move || {
            jobs.into_par_iter().for_each_with(tx, |tx, (id, path)| {
                let _ = tx.send((id, analyze_file(&path, &cache)));
            });
        });
        for (id, result) in rx {
            let record = {
                let Ok(db) = db.lock() else { return };
                let _ = match &result {
                    Ok(a) => db.set_analysis(id, a),
                    Err(e) => db.set_status(id, FileStatus::Error, Some(&e.to_string())),
                };
                db.get_file(id)
            };
            if let Ok(rec) = record {
                let _ = app.emit("file-updated", rec);
            }
        }
        let _ = app.emit("analysis-idle", ());
    });
}

/// Adds files/folders to a project and queues them for background analysis.
/// Returns the new records immediately (status `pending`).
#[tauri::command]
pub async fn import_paths(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: i64,
    paths: Vec<String>,
) -> CmdResult<Vec<FileRecord>> {
    let files = expand_paths(&paths);
    let added = with_db(&state, |db| {
        let mut added = Vec::new();
        for p in &files {
            if let Some(rec) = db.add_file(project_id, p)? {
                added.push(rec);
            }
        }
        Ok(added)
    })?;
    // CAD files only need their fingerprint; everything else is analysed.
    let mut jobs = Vec::new();
    let mut out = Vec::with_capacity(added.len());
    for rec in added {
        let path = PathBuf::from(&rec.path);
        if is_cad(&path) {
            let rec = with_db(&state, |db| {
                match file_fingerprint(&path) {
                    Ok((size, mtime)) => db.set_cad_ready(rec.id, size, mtime)?,
                    Err(_) => db.set_status(rec.id, FileStatus::Missing, Some("source file not found"))?,
                }
                db.get_file(rec.id)
            })?;
            out.push(rec);
        } else {
            jobs.push((rec.id, path));
            out.push(rec);
        }
    }
    spawn_analysis(app, state.db.clone(), state.cache.clone(), jobs);
    Ok(out)
}

/// Removes project associations. Never deletes files on disk.
#[tauri::command]
pub async fn remove_files(state: State<'_, AppState>, ids: Vec<i64>) -> CmdResult<()> {
    with_db(&state, |db| db.remove_files(&ids))
}

#[tauri::command]
pub async fn set_file_material(
    state: State<'_, AppState>,
    id: i64,
    material_id: Option<i64>,
) -> CmdResult<()> {
    with_db(&state, |db| db.set_file_material(id, material_id))
}

/// Marks missing files, and re-analyses files whose size or mtime changed
/// (plus anything pending or failed). Cheap: only `stat`s unchanged files.
#[tauri::command]
pub async fn check_files(app: AppHandle, state: State<'_, AppState>, project_id: i64) -> CmdResult<usize> {
    let jobs = with_db(&state, |db| {
        let mut jobs = Vec::new();
        for f in db.list_files(project_id)? {
            let path = PathBuf::from(&f.path);
            match file_fingerprint(&path) {
                Err(_) => {
                    if f.status != FileStatus::Missing {
                        db.set_status(f.id, FileStatus::Missing, Some("source file not found"))?;
                    }
                }
                Ok((size, mtime)) if is_cad(&path) => {
                    if f.status != FileStatus::Ready || size != f.size_bytes || mtime != f.mtime_ms {
                        db.set_cad_ready(f.id, size, mtime)?;
                    }
                }
                Ok((size, mtime)) => {
                    let changed = size != f.size_bytes || mtime != f.mtime_ms;
                    if changed || f.status != FileStatus::Ready {
                        db.set_status(f.id, FileStatus::Pending, None)?;
                        jobs.push((f.id, path));
                    }
                }
            }
        }
        Ok(jobs)
    })?;
    let n = jobs.len();
    spawn_analysis(app, state.db.clone(), state.cache.clone(), jobs);
    Ok(n)
}

/// Wall thickness per triangle (LE f32, mm; -1 = not measured) for the viewer's thin-wall colouring.
#[tauri::command]
pub async fn get_thickness_map(state: State<'_, AppState>, file_id: i64) -> CmdResult<Response> {
    let file = with_db(&state, |db| db.get_file(file_id))?;
    let hash = file.hash.ok_or("model isn't analysed yet")?;
    let inverted = file.stats.as_ref().is_some_and(|s| s.inverted);
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || cache.thickness_bytes(&hash, inverted))
        .await
        .map_err(err)?
        .map(Response::new)
        .map_err(err)
}

/// Raw little-endian f32 triangle soup for the viewer.
#[tauri::command]
pub async fn get_mesh(state: State<'_, AppState>, file_id: i64) -> CmdResult<Response> {
    let file = with_db(&state, |db| db.get_file(file_id))?;
    if let Some(bytes) = file.hash.as_deref().and_then(|h| state.cache.load_mesh_bytes(h).ok()) {
        return Ok(Response::new(bytes));
    }
    // Cache was cleared or never written: rebuild it.
    let a = analyze_file(Path::new(&file.path), &state.cache).map_err(err)?;
    with_db(&state, |db| db.set_analysis(file_id, &a))?;
    state.cache.load_mesh_bytes(&a.hash).map(Response::new).map_err(err)
}

// ---------- standalone viewer (double-clicked STL; nothing is saved to the DB) ----------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedFile {
    path: String,
    name: String,
    /// Cache key for `view_mesh` / `view_thickness`.
    hash: String,
    stats: forma_core::mesh::MeshStats,
}

/// The model path this viewer window was opened for (`None` in the main window).
#[tauri::command]
pub async fn viewer_target(
    window: tauri::WebviewWindow,
    targets: State<'_, crate::ViewerTargets>,
) -> CmdResult<Option<String>> {
    let map = targets.0.lock().map_err(err)?;
    Ok(map.get(window.label()).cloned())
}

/// Parses a model into the geometry cache (not into any project) for the viewer window.
#[tauri::command]
pub async fn view_file(state: State<'_, AppState>, path: String) -> CmdResult<ViewedFile> {
    let p = PathBuf::from(&path);
    if !forma_core::model::is_viewable(&p) {
        return Err("Forma can only show .stl models in the viewer".into());
    }
    let cache = state.cache.clone();
    let probe = p.clone();
    let a = tauri::async_runtime::spawn_blocking(move || analyze_file(&probe, &cache))
        .await
        .map_err(err)?
        .map_err(err)?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
    Ok(ViewedFile { path, name, hash: a.hash, stats: a.stats })
}

fn checked_hash(hash: &str) -> CmdResult<()> {
    if forma_core::cache::is_valid_hash(hash) {
        Ok(())
    } else {
        Err("invalid model key".into())
    }
}

/// Raw LE f32 triangle soup of a model opened with `view_file`.
#[tauri::command]
pub async fn view_mesh(state: State<'_, AppState>, hash: String) -> CmdResult<Response> {
    checked_hash(&hash)?;
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || cache.load_mesh_bytes(&hash))
        .await
        .map_err(err)?
        .map(Response::new)
        .map_err(err)
}

/// Per-triangle wall thickness of a model opened with `view_file`.
#[tauri::command]
pub async fn view_thickness(state: State<'_, AppState>, hash: String, inverted: bool) -> CmdResult<Response> {
    checked_hash(&hash)?;
    let cache = state.cache.clone();
    tauri::async_runtime::spawn_blocking(move || cache.thickness_bytes(&hash, inverted))
        .await
        .map_err(err)?
        .map(Response::new)
        .map_err(err)
}

/// Brings the main Forma window forward, creating it if only viewers are open.
#[tauri::command]
pub async fn show_main_window(app: AppHandle) -> CmdResult<()> {
    crate::show_main(&app).map_err(err)
}

#[tauri::command]
pub async fn set_file_quantity(state: State<'_, AppState>, id: i64, quantity: i64) -> CmdResult<()> {
    with_db(&state, |db| db.set_file_quantity(id, quantity))
}

#[tauri::command]
pub async fn set_slicer_weight(state: State<'_, AppState>, id: i64, grams: Option<f64>) -> CmdResult<()> {
    with_db(&state, |db| db.set_slicer_weight(id, grams))
}

// ---------- slicer files ----------

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlicerImport {
    path: String,
    name: String,
    report: Option<SlicerReport>,
    error: Option<String>,
    /// Models this file was matched to (empty when unmatched).
    assignments: Vec<Assignment>,
}

/// Reads G-code / sliced 3MF files and matches each to the project's models.
/// Nothing is saved; the UI applies the results with `apply_slicer`.
#[tauri::command]
pub async fn read_slicer_files(
    state: State<'_, AppState>,
    project_id: i64,
    paths: Vec<String>,
) -> CmdResult<Vec<SlicerImport>> {
    let models: Vec<(i64, String, f64)> = with_db(&state, |db| summary::project_summary(db, project_id))?
        .files
        .iter()
        .map(|f| (f.file.id, f.file.name.clone(), f.estimate.as_ref().map_or(0.0, |e| e.weight_g)))
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_par_iter()
            .map(|path| {
                let p = PathBuf::from(&path);
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let _permit = forma_core::memgate::acquire(std::fs::metadata(&p).map_or(0, |m| m.len()));
                match slicer::parse_file(&p) {
                    Ok(report) => {
                        let assignments = slicer::match_models(&report, &name, &models);
                        SlicerImport { path, name, report: Some(report), error: None, assignments }
                    }
                    Err(e) => SlicerImport { path, name, report: None, error: Some(e.to_string()), assignments: vec![] },
                }
            })
            .collect()
    })
    .await
    .map_err(err)
}

/// Saves a slicer result on one model (values are per copy).
#[tauri::command]
pub async fn apply_slicer(
    state: State<'_, AppState>,
    file_id: i64,
    grams: Option<f64>,
    time_s: Option<f64>,
    source: String,
) -> CmdResult<()> {
    with_db(&state, |db| db.set_slicer_result(file_id, grams, time_s, &source))
}

#[tauri::command]
pub async fn set_project_quote(state: State<'_, AppState>, id: i64, quote: serde_json::Value) -> CmdResult<()> {
    with_db(&state, |db| db.set_project_quote(id, &quote))
}

/// Reads a dropped BOM file (CSV/TSV/TXT, up to 5 MB).
#[tauri::command]
pub async fn read_text_file(path: String) -> CmdResult<String> {
    let p = PathBuf::from(&path);
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !["csv", "tsv", "txt"].contains(&ext.as_str()) {
        return Err("Drop a .csv, .tsv or .txt BOM file.".into());
    }
    if std::fs::metadata(&p).map_err(err)?.len() > 5 * 1024 * 1024 {
        return Err("That file is too large for a BOM (over 5 MB).".into());
    }
    let bytes = std::fs::read(&p).map_err(err)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[tauri::command]
pub async fn get_setting(state: State<'_, AppState>, key: String) -> CmdResult<Option<String>> {
    if key.starts_with("pandora.") {
        return Err("not available".into());
    }
    with_db(&state, |db| db.get_setting(&key))
}

#[tauri::command]
pub async fn put_setting(state: State<'_, AppState>, key: String, value: String) -> CmdResult<()> {
    if key.starts_with("pandora.") {
        return Err("not available".into());
    }
    with_db(&state, |db| db.put_setting(&key, &value))
}

#[tauri::command]
pub async fn link_pandora_project(
    state: State<'_, AppState>,
    id: i64,
    pandora_project_id: Option<i64>,
) -> CmdResult<Project> {
    with_db(&state, |db| db.link_pandora_project(id, pandora_project_id))
}

/// Start-up recovery: re-queue files whose analysis was interrupted or predates
/// the current stats format.
pub fn requeue_stale(app: AppHandle, state: &AppState) {
    // CAD files left pending (app closed mid-import) only need their fingerprint.
    let _ = with_db(state, |db| {
        for f in db.list_all_files()? {
            let path = PathBuf::from(&f.path);
            if f.status == FileStatus::Pending && is_cad(&path) {
                match file_fingerprint(&path) {
                    Ok((size, mtime)) => db.set_cad_ready(f.id, size, mtime)?,
                    Err(_) => db.set_status(f.id, FileStatus::Missing, Some("source file not found"))?,
                }
            }
        }
        Ok(())
    });
    let jobs = with_db(state, |db| {
        Ok(db
            .list_all_files()?
            .into_iter()
            .filter(|f| !is_cad(Path::new(&f.path)))
            .filter(|f| match f.status {
                FileStatus::Pending => true,
                FileStatus::Ready => f.stats.as_ref().is_none_or(|s| s.version < STATS_VERSION),
                _ => false,
            })
            .map(|f| (f.id, PathBuf::from(f.path)))
            .collect::<Vec<_>>())
    })
    .unwrap_or_default();
    spawn_analysis(app, state.db.clone(), state.cache.clone(), jobs);
}

/// Opens a project file in the program Windows associates with it (the CAD modeller,
/// slicer or viewer). Takes a file id, so only files in a project can be opened.
#[tauri::command]
pub async fn open_file_external(app: AppHandle, state: State<'_, AppState>, file_id: i64) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let file = with_db(&state, |db| db.get_file(file_id))?;
    if !Path::new(&file.path).exists() {
        return Err(format!("{} is missing", file.path));
    }
    app.opener()
        .open_path(&file.path, None::<&str>)
        .map_err(|e| format!("No program is set to open .{} files: {e}", file.format))
}

/// Opens Forma's data folder in Explorer.
#[tauri::command]
pub async fn open_data_dir(app: AppHandle) -> CmdResult<()> {
    use tauri::Manager;
    use tauri_plugin_opener::OpenerExt;
    let dir = app.path().app_data_dir().map_err(err)?;
    app.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(err)
}

// ---------- Pandora (inventory + BOM editing) ----------

const PANDORA_URL: &str = "pandora.url";
const PANDORA_TOKEN: &str = "pandora.token";
const PANDORA_SNAPSHOT: &str = "pandora.snapshot";

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PandoraConfig {
    url: String,
    has_token: bool,
}

#[tauri::command]
pub async fn pandora_config(state: State<'_, AppState>) -> CmdResult<PandoraConfig> {
    with_db(&state, |db| {
        Ok(PandoraConfig {
            url: db.get_setting(PANDORA_URL)?.unwrap_or_default(),
            has_token: db.get_setting(PANDORA_TOKEN)?.is_some_and(|t| !t.is_empty()),
        })
    })
}

/// Saves the connection. `token: None` keeps the stored token. The token never leaves this machine
/// except to the database URL, and is never sent back to the UI.
#[tauri::command]
pub async fn pandora_save_config(
    state: State<'_, AppState>,
    url: String,
    token: Option<String>,
) -> CmdResult<()> {
    with_db(&state, |db| {
        db.put_setting(PANDORA_URL, url.trim())?;
        if let Some(t) = token {
            db.put_setting(PANDORA_TOKEN, t.trim())?;
        }
        Ok(())
    })
}

/// Last synced inventory, available offline.
#[tauri::command]
pub async fn pandora_snapshot(state: State<'_, AppState>) -> CmdResult<Option<Snapshot>> {
    with_db(&state, |db| {
        Ok(db.get_setting(PANDORA_SNAPSHOT)?.and_then(|s| serde_json::from_str(&s).ok()))
    })
}

fn pandora_credentials(state: &AppState) -> CmdResult<(String, String)> {
    let (url, token) = with_db(state, |db| {
        Ok((db.get_setting(PANDORA_URL)?.unwrap_or_default(), db.get_setting(PANDORA_TOKEN)?.unwrap_or_default()))
    })?;
    if url.is_empty() || token.is_empty() {
        return Err("Pandora is not connected yet. Add the database URL and token in Settings.".into());
    }
    Ok((url, token))
}

fn store_snapshot(state: &AppState, snap: &Snapshot) -> CmdResult<()> {
    let json = serde_json::to_string(snap).map_err(err)?;
    with_db(state, |db| db.put_setting(PANDORA_SNAPSHOT, &json))
}

#[tauri::command]
pub async fn pandora_sync(state: State<'_, AppState>) -> CmdResult<Snapshot> {
    let (url, token) = pandora_credentials(&state)?;
    let snap = tauri::async_runtime::spawn_blocking(move || pandora::fetch_snapshot(&url, &token))
        .await
        .map_err(err)?
        .map_err(err)?;
    store_snapshot(&state, &snap)?;
    Ok(snap)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BomEditResult {
    /// The id of a newly created BOM.
    created_id: Option<i64>,
    /// Fresh inventory after the write.
    snapshot: Snapshot,
}

/// Writes a BOM change to Pandora, then re-reads the inventory so stock and
/// reservations reflect it.
#[tauri::command]
pub async fn pandora_bom(state: State<'_, AppState>, op: BomOp) -> CmdResult<BomEditResult> {
    let (url, token) = pandora_credentials(&state)?;
    let (created_id, snapshot) = tauri::async_runtime::spawn_blocking(move || {
        let created = pandora::apply(&url, &token, &op)?;
        Ok::<_, forma_core::Error>((created, pandora::fetch_snapshot(&url, &token)?))
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    store_snapshot(&state, &snapshot)?;
    Ok(BomEditResult { created_id, snapshot })
}

// ---------- materials ----------

#[tauri::command]
pub async fn list_materials(state: State<'_, AppState>) -> CmdResult<Vec<Material>> {
    with_db(&state, |db| db.list_materials())
}

#[tauri::command]
pub async fn save_material(state: State<'_, AppState>, material: Material) -> CmdResult<Material> {
    with_db(&state, |db| db.save_material(&material))
}

#[tauri::command]
pub async fn delete_material(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    with_db(&state, |db| db.delete_material(id))
}
