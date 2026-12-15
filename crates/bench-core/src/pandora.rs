//! Client for Pandora, the electronics-parts inventory (Turso / libSQL).
//!
//! One HTTP round trip to the libSQL "Hrana over HTTP" pipeline endpoint reads
//! parts, supplier links, projects, BOM lines and remembered BOM matches.
//! Stock maths mirrors Pandora: `reserved` = required qty of BOM lines in
//! `planned` projects, `available` = quantity − reserved.
//!
//! Writes are limited to BOMs (projects and their lines) and follow Pandora's
//! rules: built projects are read-only, status only moves planned ↔ cancelled
//! (building deducts stock and stays in Pandora), and `updated_at` is set
//! explicitly because Pandora's ORM normally does it.

use crate::model::now_ms;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SupplierLink {
    pub supplier: String,
    pub part_number: Option<String>,
    pub url: Option<String>,
    pub unit_price: Option<f64>,
    pub currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub value: Option<String>,
    pub package: Option<String>,
    pub location: Option<String>,
    pub specs: Option<String>,
    pub notes: Option<String>,
    pub quantity: i64,
    pub min_stock: i64,
    pub reserved: i64,
    pub available: i64,
    pub low_stock: bool,
    /// Cheapest rupee price across supplier links.
    pub unit_price_inr: Option<f64>,
    pub suppliers: Vec<SupplierLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BomLine {
    pub id: i64,
    pub part_id: Option<i64>,
    pub ref_des: Option<String>,
    pub raw_text: Option<String>,
    pub required_qty: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub notes: Option<String>,
    pub updated_at: i64,
    pub lines: Vec<BomLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub synced_at: i64,
    pub parts: Vec<Part>,
    pub projects: Vec<Project>,
    /// `bom_match` rows: normalised BOM key → part id, learned from earlier imports.
    #[serde(default)]
    pub remembered: Vec<(String, i64)>,
}

/// `libsql://db-org.turso.io` → `https://db-org.turso.io/v2/pipeline`.
fn pipeline_url(url: &str) -> Result<String> {
    let url = url.trim().trim_end_matches('/');
    let base = if let Some(rest) = url.strip_prefix("libsql://") {
        format!("https://{rest}")
    } else if url.starts_with("https://") || url.starts_with("http://") {
        url.to_string()
    } else {
        return Err(Error::Network("database URL must start with libsql:// or https://".into()));
    };
    Ok(format!("{base}/v2/pipeline"))
}

const QUERIES: [&str; 5] = [
    "SELECT id, name, category, value, package, location, specs, notes, quantity, min_stock \
     FROM part WHERE archived = 0 ORDER BY category, name",
    "SELECT part_id, supplier_name, supplier_part_number, url, unit_price, currency FROM supplier_link",
    "SELECT id, name, status, notes, updated_at FROM project ORDER BY updated_at DESC",
    "SELECT id, project_id, part_id, ref_des, raw_text, required_qty FROM project_line ORDER BY id",
    "SELECT key, part_id FROM bom_match",
];

type Row = HashMap<String, Value>;

/// Hrana values: `{"type":"integer","value":"42"}`, `{"type":"float","value":1.5}`,
/// `{"type":"text","value":"x"}`, `{"type":"null"}`.
fn cell(v: &Value) -> Value {
    match v.get("type").and_then(Value::as_str) {
        Some("integer") => v
            .get("value")
            .and_then(|x| x.as_str().and_then(|s| s.parse::<i64>().ok()).or_else(|| x.as_i64()))
            .map_or(Value::Null, Value::from),
        Some("float") | Some("text") => v.get("value").cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn parse_results(body: &Value) -> Result<Vec<Vec<Row>>> {
    let results = body
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| Error::Network("unexpected response from database".into()))?;
    let mut out = Vec::new();
    for r in results.iter().take(QUERIES.len()) {
        if r.get("type").and_then(Value::as_str) == Some("error") {
            let msg = r.pointer("/error/message").and_then(Value::as_str).unwrap_or("query failed");
            return Err(Error::Network(msg.to_string()));
        }
        let result = r
            .pointer("/response/result")
            .ok_or_else(|| Error::Network("missing query result".into()))?;
        let cols: Vec<String> = result
            .get("cols")
            .and_then(Value::as_array)
            .map(|c| c.iter().map(|c| c.get("name").and_then(Value::as_str).unwrap_or("").to_string()).collect())
            .unwrap_or_default();
        let rows = result
            .get("rows")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(Value::as_array)
                    .map(|row| cols.iter().cloned().zip(row.iter().map(cell)).collect())
                    .collect()
            })
            .unwrap_or_default();
        out.push(rows);
    }
    if out.len() != QUERIES.len() {
        return Err(Error::Network("incomplete response from database".into()));
    }
    Ok(out)
}

fn s(r: &Row, k: &str) -> Option<String> {
    r.get(k).and_then(Value::as_str).map(str::to_string).filter(|s| !s.trim().is_empty())
}
fn i(r: &Row, k: &str) -> i64 {
    r.get(k).and_then(Value::as_i64).unwrap_or(0)
}
fn f(r: &Row, k: &str) -> Option<f64> {
    r.get(k).and_then(Value::as_f64)
}

fn is_rupee(currency: &Option<String>) -> bool {
    match currency.as_deref().map(|c| c.trim().to_ascii_uppercase()) {
        None => true,
        Some(c) => c.is_empty() || c == "INR" || c == "₹" || c == "RS" || c == "RS.",
    }
}

/// Builds the snapshot from the query results (parts, suppliers, projects, lines, matches).
fn build(mut sets: Vec<Vec<Row>>) -> Snapshot {
    let remembered = sets
        .pop()
        .unwrap_or_default()
        .iter()
        .filter_map(|r| Some((s(r, "key")?, r.get("part_id")?.as_i64()?)))
        .collect();
    let line_rows = sets.pop().unwrap_or_default();
    let project_rows = sets.pop().unwrap_or_default();
    let supplier_rows = sets.pop().unwrap_or_default();
    let part_rows = sets.pop().unwrap_or_default();

    let mut suppliers: HashMap<i64, Vec<SupplierLink>> = HashMap::new();
    for r in &supplier_rows {
        suppliers.entry(i(r, "part_id")).or_default().push(SupplierLink {
            supplier: s(r, "supplier_name").unwrap_or_default(),
            part_number: s(r, "supplier_part_number"),
            url: s(r, "url"),
            unit_price: f(r, "unit_price"),
            currency: s(r, "currency"),
        });
    }

    let mut projects: Vec<Project> = project_rows
        .iter()
        .map(|r| Project {
            id: i(r, "id"),
            name: s(r, "name").unwrap_or_default(),
            status: s(r, "status").unwrap_or_else(|| "planned".into()),
            notes: s(r, "notes"),
            updated_at: i(r, "updated_at"),
            lines: Vec::new(),
        })
        .collect();
    let index: HashMap<i64, usize> = projects.iter().enumerate().map(|(n, p)| (p.id, n)).collect();
    let mut reserved: HashMap<i64, i64> = HashMap::new();
    for r in &line_rows {
        let Some(&pi) = index.get(&i(r, "project_id")) else { continue };
        let line = BomLine {
            id: i(r, "id"),
            part_id: r.get("part_id").and_then(Value::as_i64),
            ref_des: s(r, "ref_des"),
            raw_text: s(r, "raw_text"),
            required_qty: i(r, "required_qty"),
        };
        if projects[pi].status == "planned" {
            if let Some(pid) = line.part_id {
                *reserved.entry(pid).or_default() += line.required_qty;
            }
        }
        projects[pi].lines.push(line);
    }

    let parts = part_rows
        .iter()
        .map(|r| {
            let id = i(r, "id");
            let quantity = i(r, "quantity");
            let min_stock = i(r, "min_stock");
            let res = reserved.get(&id).copied().unwrap_or(0);
            let links = suppliers.remove(&id).unwrap_or_default();
            let unit_price_inr = links
                .iter()
                .filter(|l| is_rupee(&l.currency))
                .filter_map(|l| l.unit_price)
                .filter(|p| *p > 0.0)
                .min_by(f64::total_cmp);
            Part {
                id,
                name: s(r, "name").unwrap_or_default(),
                category: s(r, "category").unwrap_or_else(|| "Other".into()),
                value: s(r, "value"),
                package: s(r, "package"),
                location: s(r, "location"),
                specs: s(r, "specs"),
                notes: s(r, "notes"),
                quantity,
                min_stock,
                reserved: res,
                available: quantity - res,
                low_stock: quantity < min_stock,
                unit_price_inr,
                suppliers: links,
            }
        })
        .collect();

    Snapshot { synced_at: now_ms(), parts, projects, remembered }
}

fn post(url: &str, token: &str, requests: Vec<Value>) -> Result<Value> {
    let mut resp = ureq::post(&pipeline_url(url)?)
        .header("Authorization", &format!("Bearer {}", token.trim()))
        .send_json(json!({ "requests": requests }))
        .map_err(|e| match e {
            ureq::Error::StatusCode(401) | ureq::Error::StatusCode(403) => {
                Error::Network("the database rejected the token".into())
            }
            ureq::Error::StatusCode(404) => Error::Network("database not found: check the URL".into()),
            other => Error::Network(other.to_string()),
        })?;
    resp.body_mut().read_json().map_err(|e| Error::Network(e.to_string()))
}

/// Reads the whole inventory in one request. Blocking; call it off the UI thread.
pub fn fetch_snapshot(url: &str, token: &str) -> Result<Snapshot> {
    let mut requests: Vec<Value> = QUERIES
        .iter()
        .map(|q| json!({ "type": "execute", "stmt": { "sql": q } }))
        .collect();
    requests.push(json!({ "type": "close" }));
    Ok(build(parse_results(&post(url, token, requests)?)?))
}

// ---------------------------------------------------------------- writes

/// One BOM line as the editor sends it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineInput {
    pub part_id: Option<i64>,
    #[serde(default)]
    pub raw_text: Option<String>,
    #[serde(default)]
    pub ref_des: Option<String>,
    pub required_qty: i64,
}

/// A BOM change. Each runs as one transaction against Pandora.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum BomOp {
    CreateProject {
        name: String,
        notes: Option<String>,
        #[serde(default)]
        lines: Vec<LineInput>,
        #[serde(default)]
        remember: Vec<(String, i64)>,
    },
    UpdateProject { id: i64, name: String, notes: Option<String> },
    SetStatus { id: i64, status: String },
    DeleteProject { id: i64 },
    AddLines {
        project_id: i64,
        lines: Vec<LineInput>,
        #[serde(default)]
        replace: bool,
        /// (key, part id) pairs to remember for the next import, like Pandora's BOM import.
        #[serde(default)]
        remember: Vec<(String, i64)>,
    },
    UpdateLine { id: i64, line: LineInput },
    RemoveLine { id: i64 },
}

#[derive(Debug, Clone)]
enum Arg {
    Int(i64),
    Text(String),
    Null,
}

impl Arg {
    fn json(&self) -> Value {
        match self {
            Arg::Int(n) => json!({"type": "integer", "value": n.to_string()}),
            Arg::Text(t) => json!({"type": "text", "value": t}),
            Arg::Null => json!({"type": "null"}),
        }
    }
}

fn opt_text(v: &Option<String>, max: usize) -> Arg {
    match v.as_deref().map(str::trim) {
        Some(t) if !t.is_empty() => Arg::Text(t.chars().take(max).collect()),
        _ => Arg::Null,
    }
}
fn opt_int(v: Option<i64>) -> Arg {
    v.map_or(Arg::Null, Arg::Int)
}

fn bad(msg: &str) -> Error {
    Error::Parse(msg.to_string())
}

fn check_name(name: &str) -> Result<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 200 {
        return Err(bad("A BOM name needs 1 to 200 characters."));
    }
    Ok(n.to_string())
}

fn check_line(l: &LineInput) -> Result<()> {
    let has_text = l.raw_text.as_deref().is_some_and(|t| !t.trim().is_empty());
    if l.part_id.is_none() && !has_text {
        return Err(bad("Pick a part or describe the missing item."));
    }
    if l.required_qty < 1 {
        return Err(bad("Quantity must be at least 1."));
    }
    Ok(())
}

type Stmt = (String, Vec<Arg>);

fn insert_line(project: Arg, l: &LineInput) -> Stmt {
    (
        "INSERT INTO project_line (project_id, part_id, raw_text, ref_des, required_qty) VALUES (?, ?, ?, ?, ?)".into(),
        vec![project, opt_int(l.part_id), opt_text(&l.raw_text, 500), opt_text(&l.ref_des, 5000), Arg::Int(l.required_qty)],
    )
}

/// Remembers a BOM key → part match for the next import (Pandora's `bom_match`).
fn remember_stmt(key: &str, part_id: i64, now: i64) -> Stmt {
    (
        "INSERT INTO bom_match (key, part_id, updated_at) VALUES (?, ?, ?)          ON CONFLICT(key) DO UPDATE SET part_id = excluded.part_id, updated_at = excluded.updated_at"
            .into(),
        vec![Arg::Text(key.chars().take(600).collect()), Arg::Int(part_id), Arg::Int(now)],
    )
}

fn touch(project_id: i64, now: i64) -> Stmt {
    ("UPDATE project SET updated_at = ? WHERE id = ?".into(), vec![Arg::Int(now), Arg::Int(project_id)])
}

/// Reads one scalar row per statement (used for the editability pre-check).
fn query_rows(url: &str, token: &str, sql: &str, args: Vec<Arg>) -> Result<Vec<Row>> {
    let body = post(
        url,
        token,
        vec![
            json!({"type": "execute", "stmt": {"sql": sql, "args": args.iter().map(Arg::json).collect::<Vec<_>>()}}),
            json!({"type": "close"}),
        ],
    )?;
    let r = body.pointer("/results/0").ok_or_else(|| Error::Network("unexpected response from database".into()))?;
    if r.get("type").and_then(Value::as_str) == Some("error") {
        let msg = r.pointer("/error/message").and_then(Value::as_str).unwrap_or("query failed");
        return Err(Error::Network(msg.to_string()));
    }
    let result = r.pointer("/response/result").cloned().unwrap_or(Value::Null);
    let cols: Vec<String> = result["cols"]
        .as_array()
        .map(|c| c.iter().map(|c| c["name"].as_str().unwrap_or("").to_string()).collect())
        .unwrap_or_default();
    Ok(result["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_array)
                .map(|row| cols.iter().cloned().zip(row.iter().map(cell)).collect())
                .collect()
        })
        .unwrap_or_default())
}

/// Fails unless the project exists and is not built.
fn require_editable(url: &str, token: &str, project_id: i64) -> Result<()> {
    let rows = query_rows(url, token, "SELECT status FROM project WHERE id = ?", vec![Arg::Int(project_id)])?;
    match rows.first().and_then(|r| s(r, "status")) {
        None => Err(Error::NotFound("That BOM no longer exists in Pandora.".into())),
        Some(st) if st == "built" => Err(bad("Built projects can no longer be edited.")),
        Some(_) => Ok(()),
    }
}

fn project_of_line(url: &str, token: &str, line_id: i64) -> Result<Option<i64>> {
    let rows = query_rows(url, token, "SELECT project_id FROM project_line WHERE id = ?", vec![Arg::Int(line_id)])?;
    Ok(rows.first().and_then(|r| r.get("project_id")).and_then(Value::as_i64))
}

/// Runs statements atomically as one Hrana batch: BEGIN, each step only if the
/// previous succeeded, COMMIT, and ROLLBACK if anything failed. Returns the
/// rowid written by the first statement (used for new projects).
fn run_transaction(url: &str, token: &str, stmts: Vec<Stmt>) -> Result<Option<i64>> {
    let mut steps = vec![json!({"stmt": {"sql": "BEGIN"}})];
    for (n, (sql, args)) in stmts.iter().enumerate() {
        steps.push(json!({
            "condition": {"type": "ok", "step": n},
            "stmt": {"sql": sql, "args": args.iter().map(Arg::json).collect::<Vec<_>>()}
        }));
    }
    let commit = steps.len();
    steps.push(json!({"condition": {"type": "ok", "step": commit - 1}, "stmt": {"sql": "COMMIT"}}));
    steps.push(json!({"condition": {"type": "not", "cond": {"type": "ok", "step": commit}}, "stmt": {"sql": "ROLLBACK"}}));

    let body = post(url, token, vec![json!({"type": "batch", "batch": {"steps": steps}}), json!({"type": "close"})])?;
    let r = body.pointer("/results/0").ok_or_else(|| Error::Network("unexpected response from database".into()))?;
    if r.get("type").and_then(Value::as_str) == Some("error") {
        let msg = r.pointer("/error/message").and_then(Value::as_str).unwrap_or("write failed");
        return Err(Error::Network(msg.to_string()));
    }
    let result = r.pointer("/response/result").ok_or_else(|| Error::Network("missing batch result".into()))?;
    if let Some(errs) = result.get("step_errors").and_then(Value::as_array) {
        if let Some(e) = errs.iter().find(|e| !e.is_null()) {
            let msg = e.get("message").and_then(Value::as_str).unwrap_or("write failed");
            if msg.contains("readonly") || msg.contains("not authorized") || msg.contains("permission") {
                return Err(Error::Network(
                    "Pandora refused the write: the token is read-only. Add a full-access token in Settings.".into(),
                ));
            }
            return Err(Error::Network(msg.to_string()));
        }
    }
    let rowid = result
        .get("step_results")
        .and_then(Value::as_array)
        .and_then(|rs| rs.get(1))
        .and_then(|r| r.get("last_insert_rowid"))
        .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_i64()));
    Ok(rowid)
}

/// Applies a BOM change in Pandora. Returns the new project id for `CreateProject`.
/// Blocking; call it off the UI thread.
pub fn apply(url: &str, token: &str, op: &BomOp) -> Result<Option<i64>> {
    let now = now_ms();
    match op {
        BomOp::CreateProject { name, notes, lines, remember } => {
            let name = check_name(name)?;
            lines.iter().try_for_each(check_line)?;
            let mut stmts: Vec<Stmt> = vec![(
                "INSERT INTO project (name, notes, status, created_at, updated_at) VALUES (?, ?, 'planned', ?, ?)".into(),
                vec![Arg::Text(name), opt_text(notes, 5000), Arg::Int(now), Arg::Int(now)],
            )];
            // The transaction holds the write lock after the INSERT, so max(id) is ours.
            for l in lines {
                let (sql, mut args) = insert_line(Arg::Null, l);
                args.remove(0);
                stmts.push((sql.replacen("VALUES (?,", "VALUES ((SELECT max(id) FROM project),", 1), args));
            }
            stmts.extend(remember.iter().map(|(k, p)| remember_stmt(k, *p, now)));
            run_transaction(url, token, stmts)
        }
        BomOp::UpdateProject { id, name, notes } => {
            let name = check_name(name)?;
            require_editable(url, token, *id)?;
            run_transaction(
                url,
                token,
                vec![(
                    "UPDATE project SET name = ?, notes = ?, updated_at = ? WHERE id = ?".into(),
                    vec![Arg::Text(name), opt_text(notes, 5000), Arg::Int(now), Arg::Int(*id)],
                )],
            )
        }
        BomOp::SetStatus { id, status } => {
            if status != "planned" && status != "cancelled" {
                return Err(bad("Status can only be planned or cancelled here; build in Pandora."));
            }
            require_editable(url, token, *id)?;
            run_transaction(
                url,
                token,
                vec![(
                    "UPDATE project SET status = ?, updated_at = ? WHERE id = ?".into(),
                    vec![Arg::Text(status.clone()), Arg::Int(now), Arg::Int(*id)],
                )],
            )
        }
        BomOp::DeleteProject { id } => {
            require_editable(url, token, *id)?;
            run_transaction(
                url,
                token,
                vec![
                    ("DELETE FROM project_line WHERE project_id = ?".into(), vec![Arg::Int(*id)]),
                    ("DELETE FROM project WHERE id = ?".into(), vec![Arg::Int(*id)]),
                ],
            )
        }
        BomOp::AddLines { project_id, lines, replace, remember } => {
            if lines.is_empty() {
                return Err(bad("Nothing to add."));
            }
            lines.iter().try_for_each(check_line)?;
            require_editable(url, token, *project_id)?;
            let mut stmts = Vec::new();
            if *replace {
                stmts.push(("DELETE FROM project_line WHERE project_id = ?".into(), vec![Arg::Int(*project_id)]));
            }
            stmts.extend(lines.iter().map(|l| insert_line(Arg::Int(*project_id), l)));
            for (key, part) in remember {
                stmts.push((
                    "INSERT INTO bom_match (key, part_id, updated_at) VALUES (?, ?, ?) \
                     ON CONFLICT(key) DO UPDATE SET part_id = excluded.part_id, updated_at = excluded.updated_at"
                        .into(),
                    vec![Arg::Text(key.chars().take(600).collect()), Arg::Int(*part), Arg::Int(now)],
                ));
            }
            stmts.push(touch(*project_id, now));
            run_transaction(url, token, stmts).map(|_| None)
        }
        BomOp::UpdateLine { id, line } => {
            check_line(line)?;
            let project = project_of_line(url, token, *id)?
                .ok_or_else(|| Error::NotFound("That line no longer exists.".into()))?;
            require_editable(url, token, project)?;
            run_transaction(
                url,
                token,
                vec![
                    (
                        "UPDATE project_line SET part_id = ?, raw_text = ?, ref_des = ?, required_qty = ? WHERE id = ?"
                            .into(),
                        vec![
                            opt_int(line.part_id),
                            opt_text(&line.raw_text, 500),
                            opt_text(&line.ref_des, 5000),
                            Arg::Int(line.required_qty),
                            Arg::Int(*id),
                        ],
                    ),
                    touch(project, now),
                ],
            )
            .map(|_| None)
        }
        BomOp::RemoveLine { id } => {
            let Some(project) = project_of_line(url, token, *id)? else { return Ok(None) };
            require_editable(url, token, project)?;
            run_transaction(
                url,
                token,
                vec![("DELETE FROM project_line WHERE id = ?".into(), vec![Arg::Int(*id)]), touch(project, now)],
            )
            .map(|_| None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(n: i64) -> Value {
        json!({"type":"integer","value": n.to_string()})
    }
    fn text(s: &str) -> Value {
        json!({"type":"text","value": s})
    }
    fn null() -> Value {
        json!({"type":"null"})
    }
    fn result(cols: &[&str], rows: Vec<Vec<Value>>) -> Value {
        json!({"type":"ok","response":{"type":"execute","result":{
            "cols": cols.iter().map(|c| json!({"name": c})).collect::<Vec<_>>(),
            "rows": rows }}})
    }

    #[test]
    fn url_conversion() {
        assert_eq!(pipeline_url("libsql://a-b.turso.io/").unwrap(), "https://a-b.turso.io/v2/pipeline");
        assert!(pipeline_url("a-b.turso.io").is_err());
    }

    #[test]
    fn snapshot_reserves_planned_lines_and_picks_rupee_price() {
        let body = json!({"results": [
            result(&["id","name","category","value","package","location","specs","notes","quantity","min_stock"],
                vec![vec![int(1), text("Resistor 10k"), text("Resistor"), text("10k"), text("0603"), null(), null(), null(), int(100), int(20)],
                     vec![int(2), text("ESP32-C3"), text("Module"), null(), null(), null(), null(), null(), int(1), int(2)]]),
            result(&["part_id","supplier_name","supplier_part_number","url","unit_price","currency"],
                vec![vec![int(1), text("LCSC"), null(), null(), json!({"type":"float","value":0.5}), text("USD")],
                     vec![int(1), text("Robu"), null(), null(), json!({"type":"float","value":0.8}), text("INR")]]),
            result(&["id","name","status","notes","updated_at"],
                vec![vec![int(7), text("Sensor hub"), text("planned"), null(), int(5)],
                     vec![int(8), text("Old"), text("built"), null(), int(4)]]),
            result(&["id","project_id","part_id","ref_des","raw_text","required_qty"],
                vec![vec![int(1), int(7), int(1), text("R1,R2"), null(), int(30)],
                     vec![int(2), int(8), int(1), null(), null(), int(50)],
                     vec![int(3), int(7), null(), null(), text("JST-PH 4p"), int(2)]]),
            result(&["key","part_id"], vec![vec![text("10000|0603"), int(1)]]),
            {"type":"ok","response":{"type":"close"}}
        ]});
        let snap = build(parse_results(&body).unwrap());
        let r = &snap.parts[0];
        assert_eq!((r.reserved, r.available), (30, 70));
        assert_eq!(r.unit_price_inr, Some(0.8));
        assert!(snap.parts[1].low_stock);
        assert_eq!(snap.projects[0].lines.len(), 2);
        assert_eq!(snap.projects[0].lines[1].part_id, None);
        assert_eq!(snap.remembered, vec![("10000|0603".to_string(), 1)]);
    }

    /// Live check of the batch format against a real database; read-only (no writes).
    /// `BENCH_PANDORA_URL=... BENCH_PANDORA_TOKEN=... cargo test -p bench-core live_ -- --ignored`
    #[test]
    #[ignore]
    fn live_transaction_roundtrip() {
        let (Ok(url), Ok(token)) = (std::env::var("BENCH_PANDORA_URL"), std::env::var("BENCH_PANDORA_TOKEN")) else {
            return;
        };
        let rowid = run_transaction(&url, &token, vec![("SELECT count(*) FROM project".into(), vec![])]).unwrap();
        assert_eq!(rowid, None);
        let err = apply(&url, &token, &BomOp::UpdateProject { id: -42, name: "x".into(), notes: None }).unwrap_err();
        assert!(err.to_string().contains("no longer exists"), "{err}");
        let bad = run_transaction(&url, &token, vec![("SELECT * FROM no_such_table".into(), vec![])]).unwrap_err();
        assert!(bad.to_string().contains("no_such_table"), "{bad}");
    }

    /// Live end-to-end BOM edit test. WRITES to the database: creates a BOM named
    /// "Bench live test (safe to delete)", exercises every op, then deletes it.
    /// Ops are built from the same JSON the UI sends, so serde is covered too.
    #[test]
    #[ignore]
    fn live_bom_edit_roundtrip() {
        let (Ok(url), Ok(token)) = (std::env::var("BENCH_PANDORA_URL"), std::env::var("BENCH_PANDORA_TOKEN")) else {
            return;
        };
        let op = |v: Value| -> BomOp { serde_json::from_value(v).unwrap() };
        let snap = fetch_snapshot(&url, &token).unwrap();
        let part = snap.parts.iter().find(|p| p.available >= 3).expect("a part with stock").clone();
        let before = part.reserved;
        let name = "Bench live test (safe to delete)";

        let id = apply(&url, &token, &op(json!({"op": "createProject", "name": name, "notes": "made by Bench's test",
            "lines": [{"partId": part.id, "refDes": "T1, T2", "requiredQty": 2},
                      {"partId": null, "rawText": "Unstocked test item", "requiredQty": 1}]})))
            .unwrap()
            .expect("new id");
        // From here on, always try to delete the test BOM.
        struct Cleanup<'a>(&'a str, &'a str, i64);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = apply(self.0, self.1, &BomOp::DeleteProject { id: self.2 });
            }
        }
        let _guard = Cleanup(&url, &token, id);

        let find = |s: &Snapshot| s.projects.iter().find(|p| p.id == id).cloned();
        let reserved = |s: &Snapshot| s.parts.iter().find(|p| p.id == part.id).unwrap().reserved;
        let s1 = fetch_snapshot(&url, &token).unwrap();
        let p1 = find(&s1).expect("created");
        eprintln!("created #{id}: {} lines, status {}", p1.lines.len(), p1.status);
        assert_eq!((p1.name.as_str(), p1.status.as_str(), p1.lines.len()), (name, "planned", 2));
        assert_eq!(reserved(&s1), before + 2, "planned BOM reserves stock");
        let stocked = p1.lines.iter().find(|l| l.part_id == Some(part.id)).unwrap().id;

        apply(&url, &token, &op(json!({"op": "addLines", "projectId": id,
            "lines": [{"partId": null, "rawText": "Extra", "refDes": "X1", "requiredQty": 4}]}))).unwrap();
        apply(&url, &token, &op(json!({"op": "updateLine", "id": stocked,
            "line": {"partId": part.id, "refDes": "T1, T2, T3", "requiredQty": 3}}))).unwrap();
        let s2 = fetch_snapshot(&url, &token).unwrap();
        let p2 = find(&s2).unwrap();
        assert_eq!(p2.lines.len(), 3);
        assert_eq!(reserved(&s2), before + 3, "qty update moves the reservation");
        let extra = p2.lines.iter().find(|l| l.raw_text.as_deref() == Some("Extra")).unwrap().id;
        apply(&url, &token, &op(json!({"op": "removeLine", "id": extra}))).unwrap();

        apply(&url, &token, &op(json!({"op": "setStatus", "id": id, "status": "cancelled"}))).unwrap();
        apply(&url, &token, &op(json!({"op": "updateProject", "id": id, "name": format!("{name} ✓"), "notes": null}))).unwrap();
        let s3 = fetch_snapshot(&url, &token).unwrap();
        let p3 = find(&s3).unwrap();
        assert_eq!((p3.status.as_str(), p3.lines.len(), p3.notes.clone()), ("cancelled", 2, None));
        assert!(p3.name.ends_with('✓'));
        assert_eq!(reserved(&s3), before, "cancelled BOM releases stock");
        assert!(p3.updated_at >= p1.updated_at);
        let bad = apply(&url, &token, &op(json!({"op": "setStatus", "id": id, "status": "built"}))).unwrap_err();
        assert!(bad.to_string().contains("planned or cancelled"));

        apply(&url, &token, &op(json!({"op": "deleteProject", "id": id}))).unwrap();
        let s4 = fetch_snapshot(&url, &token).unwrap();
        assert!(find(&s4).is_none(), "deleted");
        let orphans = query_rows(&url, &token, "SELECT count(*) AS n FROM project_line WHERE project_id = ?", vec![Arg::Int(id)]).unwrap();
        assert_eq!(orphans[0].get("n").and_then(Value::as_i64), Some(0), "lines deleted too");
        assert_eq!(reserved(&s4), before);
        eprintln!("all BOM ops OK; test BOM #{id} deleted");
    }

    #[test]
    fn query_error_is_reported() {
        let body = json!({"results": [{"type":"error","error":{"message":"no such table: part"}}]});
        assert!(parse_results(&body).unwrap_err().to_string().contains("no such table"));
    }
}
