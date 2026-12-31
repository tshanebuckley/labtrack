//! SQL tables made from the entries, for searching (`query`) and for anything else that reads SQLite.
//!
//! The entries are the record; these tables are only a view of them and are made again when they are out of
//! date (a new labtrack, a new template). Each step of a graph template has a table for each of its
//! versions, `step_rna_lysate_v1`, with a column for each of its fields; the view `step_rna_lysate` has all
//! versions together, with NULL where a version had no such field.
//!
//! What is planned is in them too, marked `planned`.

use crate::condition::{Asked, Field, FieldKind, text};
use crate::event::Class;
use crate::library::{Sample, TrackKind};
use crate::state::{Node, Track};
use crate::{Result, report};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use std::collections::BTreeMap;

/// Raise it when the tables below change: they are then made anew.
const VERSION: &str = "1";
const NAMES: [&str; 7] = ["graphs", "about", "nodes", "spots", "exposures", "sources", "inputs"];
const TABLES: &str = "
    CREATE TABLE graphs (id TEXT PRIMARY KEY, kind TEXT, version INTEGER, name TEXT, started TEXT, by TEXT, completed TEXT,
        entries INTEGER, last TEXT);
    -- what was asked at the start (cell line)
    CREATE TABLE about (graph TEXT, condition TEXT, name TEXT, text TEXT, record TEXT);
    -- vessels and samples
    CREATE TABLE nodes (id TEXT PRIMARY KEY, graph TEXT, code TEXT, class TEXT, kind TEXT, version INTEGER, kind_name TEXT, label TEXT,
        made TEXT, made_at TEXT, by TEXT, passage INTEGER, age INTEGER, collected TEXT, fixed TEXT, stained TEXT, count INTEGER,
        unit TEXT, box TEXT, position TEXT, temperature REAL, location TEXT, detail TEXT, active INTEGER, planned INTEGER);
    -- the contents of each: one, without a well, or a plate's wells
    CREATE TABLE spots (node TEXT, well TEXT, count INTEGER, coverslip INTEGER, active INTEGER);
    CREATE TABLE exposures (node TEXT, well TEXT, event TEXT, condition TEXT, name TEXT, text TEXT, detail TEXT, stain INTEGER,
        from_day TEXT, until_day TEXT, record TEXT, planned INTEGER);
    CREATE TABLE sources (node TEXT, source TEXT, well TEXT, taken INTEGER);
    -- samples of other graphs in a run
    CREATE TABLE inputs (node TEXT, graph TEXT, source TEXT, code TEXT);
    CREATE INDEX nodes_graph ON nodes (graph);
    CREATE INDEX nodes_code ON nodes (code);
    CREATE INDEX nodes_kind ON nodes (kind);
    CREATE INDEX spots_node ON spots (node);
    CREATE INDEX exposures_node ON exposures (node, well);
    CREATE INDEX exposures_condition ON exposures (condition, text);
    CREATE INDEX sources_node ON sources (node);
    CREATE INDEX inputs_node ON inputs (node);
    CREATE INDEX inputs_source ON inputs (source);
";
/// The columns of `nodes` that a step's view has before its own fields.
/// What a measured field's column is prefixed with, so the two phases cannot collide.
const DATA: &str = "data_";

const COMMON: [&str; 21] = [
    "id",
    "graph",
    "code",
    "kind_name",
    "label",
    "made",
    "made_at",
    "by",
    "age",
    "collected",
    "fixed",
    "stained",
    "count",
    "unit",
    "box",
    "position",
    "temperature",
    "detail",
    "active",
    "planned",
    "version",
];

fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}
fn table(s: &Sample) -> String {
    format!("step_{}_v{}", s.id, s.version.max(1))
}

/// What a step's field is called in SQL. A step's two phases can use the same key for different
/// things, so what is measured is prefixed and the initial phase keeps the plain name it always had.
fn column_name(f: &Field, prefix: &str) -> String {
    match COMMON.iter().any(|c| c.eq_ignore_ascii_case(&f.key)) {
        true => format!("{prefix}field_{}", f.key),
        false => format!("{prefix}{}", f.key),
    }
}

/// A step's columns: name and SQL type, for both phases. A number has its unit in a column of its own.
fn columns(s: &Sample) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &str)> = vec![];
    for (fields, prefix) in [(&s.fields, ""), (&s.data, DATA)] {
        for f in fields {
            let key = column_name(f, prefix);
            let mut add = |name: String, kind| {
                if !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                    out.push((name, kind));
                }
            };
            add(key.clone(), if f.kind == FieldKind::Number { "REAL" } else { "TEXT" });
            if !f.units.is_empty() {
                add(format!("{key}_unit"), "TEXT");
            }
        }
    }
    out
}

fn values(s: &Sample, n: &Node) -> Vec<Sql> {
    let mut by_name: BTreeMap<String, Sql> = BTreeMap::new();
    for (fields, prefix, rec) in [(&s.fields, "", &n.fields), (&s.data, DATA, &n.data)] {
        let word = |key: &str| Some(text(rec, key)).filter(|v| !v.is_empty()).map_or(Sql::Null, |v| Sql::Text(v.into()));
        for f in fields {
            let key = column_name(f, prefix);
            let value = match f.kind {
                FieldKind::Number => text(rec, &f.key).parse::<f64>().map_or(Sql::Null, Sql::Real),
                FieldKind::Items => rec.get(&f.key).map_or(Sql::Null, |v| Sql::Text(v.to_string())),
                _ => word(&f.key),
            };
            by_name.entry(key.clone()).or_insert(value);
            if !f.units.is_empty() {
                by_name.entry(format!("{key}_unit")).or_insert(word(&f.unit_key()));
            }
        }
    }
    columns(s).into_iter().map(|(c, _)| by_name.remove(&c).unwrap_or(Sql::Null)).collect()
}

fn steps(templates: &[TrackKind]) -> Vec<&Sample> {
    let mut out: Vec<&Sample> = vec![];
    for s in templates.iter().flat_map(|t| t.samples()) {
        if !out.iter().any(|o| o.id == s.id && o.version.max(1) == s.version.max(1)) {
            out.push(s);
        }
    }
    out.sort_by_key(|s| (s.id.clone(), s.version));
    out
}

/// A table for each step (and version) that has none, and the views over all versions.
pub fn add_steps(db: &Connection, templates: &[TrackKind]) -> Result<()> {
    let steps = steps(templates);
    for s in &steps {
        let fields: String = columns(s).iter().map(|(n, t)| format!(", {} {t}", quoted(n))).collect();
        db.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {} (id TEXT PRIMARY KEY{fields})", quoted(&table(s))))?;
    }
    let mut ids: Vec<&str> = steps.iter().map(|s| s.id.as_str()).collect();
    ids.dedup();
    for id in ids {
        let versions: Vec<&&Sample> = steps.iter().filter(|s| s.id == id).collect();
        let mut all: Vec<String> = vec![];
        for (name, _) in versions.iter().flat_map(|s| columns(s)) {
            if !all.iter().any(|a| a.eq_ignore_ascii_case(&name)) {
                all.push(name);
            }
        }
        let each = versions.iter().map(|s| {
            let own = columns(s);
            let fields: String = all
                .iter()
                .map(|name| match own.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                    Some((n, _)) => format!(", s.{} AS {}", quoted(n), quoted(name)),
                    None => format!(", NULL AS {}", quoted(name)),
                })
                .collect();
            let common = COMMON.map(|c| format!("n.{c}")).join(", ");
            format!("SELECT {common}{fields} FROM nodes n JOIN {} s ON s.id = n.id", quoted(&table(s)))
        });
        let view = quoted(&format!("step_{id}"));
        db.execute_batch(&format!("DROP VIEW IF EXISTS {view}; CREATE VIEW {view} AS {}", each.collect::<Vec<_>>().join(" UNION ALL ")))?;
    }
    Ok(())
}

/// Make the tables if there are none, or they are another labtrack's; then the graphs that changed.
pub fn bring_up_to_date(db: &Connection, tracks: &[Track], templates: &[TrackKind]) -> Result<()> {
    let has: Option<String> = db.query_row("SELECT value FROM meta WHERE key = 'tables'", [], |r| r.get(0)).optional()?;
    let tx = db.unchecked_transaction()?;
    if has.as_deref() != Some(VERSION) {
        let old: Vec<(String, String)> = {
            let mut all = tx.prepare("SELECT type, name FROM sqlite_master WHERE type IN ('table', 'view') ORDER BY type = 'table'")?;
            let rows = all.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<_, _>>()?
        };
        for (kind, name) in old.iter().filter(|(_, n)| n.starts_with("step_") || NAMES.contains(&n.as_str())) {
            tx.execute_batch(&format!("DROP {kind} IF EXISTS {}", quoted(name)))?;
        }
        tx.execute_batch(TABLES)?;
        tx.execute("INSERT INTO meta VALUES ('tables', ?1) ON CONFLICT (key) DO UPDATE SET value = ?1", [VERSION])?;
        add_steps(&tx, templates)?;
    }
    for t in tracks {
        let now: Option<(usize, String)> = tx
            .query_row("SELECT entries, last FROM graphs WHERE id = ?1", [t.id.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if now != Some((t.events.len(), last(t))) {
            write(&tx, t, templates)?;
        }
    }
    tx.commit()?;
    Ok(())
}

fn last(t: &Track) -> String {
    t.events.iter().map(|e| e.id).max().unwrap_or_default().to_string()
}

/// A graph's rows, in place of those there were.
pub fn write(db: &Connection, t: &Track, templates: &[TrackKind]) -> Result<()> {
    let id = t.id.to_string();
    for s in steps(templates) {
        db.execute(&format!("DELETE FROM {} WHERE id IN (SELECT id FROM nodes WHERE graph = ?1)", quoted(&table(s))), [&id])?;
    }
    for name in ["spots", "exposures", "sources", "inputs"] {
        db.execute(&format!("DELETE FROM {name} WHERE node IN (SELECT id FROM nodes WHERE graph = ?1)"), [&id])?;
    }
    db.execute("DELETE FROM nodes WHERE graph = ?1", [&id])?;
    db.execute("DELETE FROM about WHERE graph = ?1", [&id])?;
    db.execute("DELETE FROM graphs WHERE id = ?1", [&id])?;

    db.execute(
        "INSERT INTO graphs VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            id,
            t.kind,
            t.template,
            t.name,
            t.started.to_string(),
            t.by,
            t.completed.map(|w| w.date.to_string()),
            t.events.len(),
            last(t)
        ],
    )?;
    for (condition, a) in &t.about {
        db.execute(
            "INSERT INTO about VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, condition, a.name, a.text, serde_json::to_string(&a.record)?],
        )?;
    }
    for n in &t.nodes {
        node(db, t, n, templates)?;
        // What is planned to be done to it.
        for x in t.ahead().node(n.id).into_iter().flat_map(|a| a.spots()) {
            exposures(db, n, x, |e| e.planned)?;
        }
    }
    for n in t.ahead().nodes.iter().filter(|n| t.node(n.id).is_none()) {
        node(db, t.ahead(), n, templates)?;
        n.spots().into_iter().try_for_each(|x| exposures(db, n, x, |e| e.planned))?;
    }
    Ok(())
}

fn node(db: &Connection, t: &Track, n: &Node, templates: &[TrackKind]) -> Result<()> {
    let id = n.id.to_string();
    let r = report::row(t, n);
    let place = n.place.clone().unwrap_or_default();
    db.execute(
        "INSERT INTO nodes VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        params![
            id,
            t.id.to_string(),
            n.code,
            if n.class == Class::Vessel { "vessel" } else { "sample" },
            n.kind,
            n.version,
            n.kind_name,
            n.label,
            n.created.date.to_string(),
            n.created.at.map(|a| a.to_utc().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
            n.by,
            n.passage,
            r.age,
            r.collected.map(|d| d.to_string()),
            r.fixed.map(|f| f.date.to_string()),
            r.stained.map(|s| s.date.to_string()),
            n.count(),
            place.unit,
            place.box_name,
            place.position,
            place.temperature,
            n.location,
            n.detail,
            n.active(),
            n.planned
        ],
    )?;
    for (well, s) in n.spots() {
        db.execute("INSERT INTO spots VALUES (?1, ?2, ?3, ?4, ?5)", params![id, well.unwrap_or(""), s.count, s.coverslip, s.active()])?;
        exposures(db, n, (well, s), |e| !e.planned)?;
    }
    for s in &n.from {
        let row = params![id, s.target.node.to_string(), s.target.well.as_deref().unwrap_or(""), s.taken];
        db.execute("INSERT INTO sources VALUES (?1, ?2, ?3, ?4)", row)?;
    }
    for l in &n.inputs {
        db.execute("INSERT INTO inputs VALUES (?1, ?2, ?3, ?4)", params![id, l.track.to_string(), l.node.to_string(), l.code])?;
    }
    let step = templates.iter().find_map(|k| k.sample(&n.kind).filter(|s| s.version.max(1) == n.version));
    if let Some(s) = step.filter(|_| n.class == Class::Sample) {
        let mut row = vec![Sql::Text(id)];
        row.extend(values(s, n));
        let marks = vec!["?"; row.len()].join(", ");
        db.execute(&format!("INSERT INTO {} VALUES ({marks})", quoted(&table(s))), params_from_iter(row))?;
    }
    Ok(())
}

fn exposures(
    db: &Connection,
    n: &Node,
    (well, s): (Option<&str>, &crate::state::Spot),
    which: impl Fn(&crate::state::Exposure) -> bool,
) -> Result<()> {
    for x in s.exposures.iter().filter(|x| which(x)) {
        db.execute(
            "INSERT INTO exposures VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                n.id.to_string(),
                well.unwrap_or(""),
                x.event.to_string(),
                x.condition,
                x.name,
                x.text,
                x.detail,
                x.stain,
                x.from.date.to_string(),
                x.until.map(|u| u.date.to_string()),
                serde_json::to_string(&x.record)?,
                x.planned
            ],
        )?;
    }
    Ok(())
}
