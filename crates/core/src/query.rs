//! Questions about vessels and samples: of one graph (the filter above it) or of everything (the Search
//! screen). A `Filter` is what a person fills in; it is asked of the tables made from the entries
//! (`tables`), so a field added to a condition or a step can be asked about at once.

use crate::store::Store;
use crate::{Result, error::refuse};
use chrono::NaiveDate;
use rusqlite::params_from_iter;
use rusqlite::types::Value as Sql;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What is looked for. What is left empty doesn't matter; all else has to hold.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    /// One graph only.
    pub graph: Option<Uuid>,
    /// Graphs of this template ("organoid").
    pub graph_kind: String,
    pub studies: Studies,
    /// Kinds of vessel or sample ("rna_lysate"); "vessel" and "sample": all of those.
    pub kinds: Vec<String>,
    /// Codes: "RL-0003, SL-1 to SL-12, CV".
    pub codes: String,
    pub conditions: Vec<Having>,
    /// The day that is between `from` and `to`.
    pub day: Day,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub status: Status,
    pub unit: String,
    pub box_name: String,
    /// Initials.
    pub by: String,
    /// Fields of the kind of sample chosen.
    pub fields: Vec<Part>,
    /// Words to be found anywhere in what is known of it.
    pub words: String,
}

/// A condition it was exposed to, a stain, or what the graph is of (a cell line).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Having {
    /// The condition's id; empty: any.
    pub condition: String,
    /// All of it, as text ("HSV1 KOS MOI 0.1").
    pub text: String,
    /// Its fields, at any depth (`virus`, `moi`, an antibody's `target`).
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    /// Empty: any of its text.
    pub key: String,
    pub op: Op,
    pub value: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    #[default]
    Contains,
    Is,
    AtLeast,
    AtMost,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Studies {
    #[default]
    All,
    Active,
    Completed,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// In use or gone; not what is only planned.
    #[default]
    Any,
    InUse,
    Gone,
    Planned,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Day {
    #[default]
    Made,
    Collected,
    Fixed,
    Stained,
    /// Under any (or the chosen) condition on one of the days.
    Exposed,
}

/// A vessel or sample that was found, and of a plate, the wells.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub graph: Uuid,
    pub node: Uuid,
    pub kind_name: String,
    pub wells: Vec<String>,
}

/// How many of a kind.
#[derive(Debug, Clone, PartialEq)]
pub struct Count {
    pub kind_name: String,
    pub n: usize,
    /// Of plates: wells.
    pub wells: usize,
}

impl Filter {
    /// Nothing is asked (but perhaps of which graph).
    pub fn is_empty(&self) -> bool {
        Filter { graph: None, ..self.clone() } == Filter::default()
    }
}

/// SQL and its values, side by side.
#[derive(Default)]
struct Asked {
    sql: Vec<String>,
    values: Vec<Sql>,
}
impl Asked {
    fn and(&mut self, sql: impl Into<String>, values: impl IntoIterator<Item = Sql>) {
        self.sql.push(sql.into());
        self.values.extend(values);
    }
}
fn word(s: impl Into<String>) -> Sql {
    Sql::Text(s.into())
}
/// For LIKE '...' ESCAPE '\': the text itself, and anywhere.
fn plain(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}
fn anywhere(s: &str) -> String {
    format!("%{}%", plain(s))
}

/// `column` compared as asked. Numbers as numbers ("0.10" is "0.1"), all else as text.
fn compare(column: &str, op: Op, value: &str) -> (String, Vec<Sql>) {
    let value = value.trim();
    let number = value.parse::<f64>().ok().filter(|n| n.is_finite());
    let is_number = format!("({column} NOT GLOB '*[^0-9.eE+-]*' AND {column} GLOB '*[0-9]*')");
    match (op, number) {
        (Op::Contains, _) => (format!("{column} LIKE ? ESCAPE '\\'"), vec![word(anywhere(value))]),
        (Op::Is, None) => (format!("{column} = ? COLLATE NOCASE"), vec![word(value)]),
        (Op::Is, Some(n)) => {
            (format!("({column} = ? COLLATE NOCASE OR ({is_number} AND CAST({column} AS REAL) = ?))"), vec![word(value), Sql::Real(n)])
        }
        (Op::AtLeast, Some(n)) => (format!("({is_number} AND CAST({column} AS REAL) >= ?)"), vec![Sql::Real(n)]),
        (Op::AtMost, Some(n)) => (format!("({is_number} AND CAST({column} AS REAL) <= ?)"), vec![Sql::Real(n)]),
        // (Dates: 2026-01-31.)
        (Op::AtLeast, None) => (format!("{column} >= ?"), vec![word(value)]),
        (Op::AtMost, None) => (format!("{column} <= ?"), vec![word(value)]),
    }
}

/// "RL-0003" as ("RL", "", 3), "rl-a3" as ("RL", "A", 3).
fn code(s: &str) -> Option<(String, String, i64)> {
    let digits = s.find(|c: char| c.is_ascii_digit())?;
    let (prefix, tag) = s[..digits].split_once('-').unwrap_or((s[..digits].trim_end(), ""));
    let letters = |s: &str| s.chars().all(|c| c.is_ascii_alphabetic());
    let ok = !prefix.is_empty() && letters(prefix) && letters(tag);
    ok.then(|| Some((prefix.to_uppercase(), tag.to_uppercase(), s[digits..].parse().ok()?))).flatten()
}

/// "RL-0003, SL-1 to SL-12, CV" as SQL.
fn codes(text: &str) -> Result<Asked> {
    let mut out = Asked::default();
    // (A code without a computer's tag means that number of any computer.)
    let letters = "'ABCDEFGHIJKLMNOPQRSTUVWXYZ'";
    let between = format!("(n.code GLOB ? AND CAST(ltrim(substr(n.code, ?), {letters}) AS INTEGER) BETWEEN ? AND ?)");
    let mut range = |prefix: &str, tag: &str, a: i64, b: i64| {
        let from = Sql::Integer((prefix.len() + tag.len()) as i64 + 2);
        let like = if tag.is_empty() { format!("{prefix}-*") } else { format!("{prefix}-{tag}[0-9]*") };
        out.and(&*between, [word(like), from, Sql::Integer(a.min(b)), Sql::Integer(a.max(b))]);
    };
    let mut others = vec![];
    for part in text.split([',', ';', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        let ends = part.split_once(" to ").or_else(|| part.split_once("..")).or_else(|| part.split_once(['–', '—']));
        if let Some((a, b)) = ends {
            let Some((prefix, tag, first)) = code(a.trim()) else { refuse!("IDs: {part:?} isn't a range (write RL-0001 to RL-0012)") };
            // ("RL-1 to 12" too)
            let last = b.trim().parse().ok().or_else(|| code(b.trim()).filter(|(p, t, _)| *p == prefix && *t == tag).map(|(_, _, n)| n));
            let Some(last) = last else { refuse!("IDs: {part:?} isn't a range (write RL-0001 to RL-0012)") };
            range(&prefix, &tag, first, last);
            continue;
        }
        for one in part.split_whitespace() {
            match code(one) {
                Some((prefix, tag, n)) => range(&prefix, &tag, n, n),
                None => others.push(one.trim_end_matches('-').to_string()),
            }
        }
    }
    for one in others {
        out.and("(n.code LIKE ? ESCAPE '\\' OR n.label LIKE ? ESCAPE '\\')", [word(format!("{}-%", plain(&one))), word(anywhere(&one))]);
    }
    Ok(out)
}

/// Whether what is typed can be read.
pub fn check(f: &Filter) -> Result<()> {
    codes(&f.codes).map(drop)
}

/// What was found, the latest first.
pub fn find(store: &Store, f: &Filter) -> Result<Vec<Found>> {
    let mut q = Asked::default();
    if let Some(g) = f.graph {
        q.and("n.graph = ?", [word(g.to_string())]);
    }
    if !f.graph_kind.is_empty() {
        q.and("g.kind = ?", [word(&*f.graph_kind)]);
    }
    match f.studies {
        Studies::All => {}
        Studies::Active => q.and("g.completed IS NULL", []),
        Studies::Completed => q.and("g.completed IS NOT NULL", []),
    }
    match f.status {
        Status::Any => q.and("n.planned = 0", []),
        Status::InUse => q.and("n.planned = 0 AND s.active = 1", []),
        Status::Gone => q.and("n.planned = 0 AND s.active = 0", []),
        Status::Planned => q.and("n.planned = 1", []),
    }
    if !f.kinds.is_empty() {
        let any = vec!["(n.kind = ? OR n.class = ?)"; f.kinds.len()].join(" OR ");
        q.and(format!("({any})"), f.kinds.iter().flat_map(|k| [word(&**k), word(&**k)]));
    }
    if !f.codes.trim().is_empty() {
        let c = codes(&f.codes)?;
        q.and(format!("({})", c.sql.join(" OR ")), c.values);
    }
    let days = |column: &str, open: Option<&str>| {
        // From one day until another (or still): it overlaps with the days asked about.
        let mut a = Asked::default();
        if let Some(d) = f.from {
            a.and(open.map_or(format!("{column} >= ?"), |u| format!("coalesce({u}, '9999') >= ?")), [word(d.to_string())]);
        }
        if let Some(d) = f.to {
            a.and(format!("{column} <= ?"), [word(d.to_string())]);
        }
        a
    };
    // An exposure of this well (or tube); a planned one only of what is planned.
    let exposure = "SELECT 1 FROM exposures x WHERE x.node = s.node AND x.well = s.well AND x.planned <= n.planned";
    for h in f.conditions.iter().filter(|h| **h != Having::default()) {
        let mut a = Asked::default();
        if !h.condition.is_empty() {
            a.and("x.condition = ?", [word(&*h.condition)]);
        }
        if !h.text.is_empty() {
            a.and("x.text = ?", [word(&*h.text)]);
        }
        for p in h.parts.iter().filter(|p| !p.value.trim().is_empty()) {
            if p.key.is_empty() {
                let (short, v) = compare("x.text", p.op, &p.value);
                let (long, w) = compare("x.detail", p.op, &p.value);
                a.and(format!("({short} OR {long})"), v.into_iter().chain(w));
            } else {
                let (sql, v) = compare("j.atom", p.op, &p.value);
                a.and(
                    format!("EXISTS (SELECT 1 FROM json_tree(x.record) j WHERE j.key = ? AND j.atom IS NOT NULL AND {sql})"),
                    std::iter::once(word(&*p.key)).chain(v),
                );
            }
        }
        let all = if a.sql.is_empty() { "1".to_string() } else { a.sql.join(" AND ") };
        // The days go with the condition: exposed to it on those days.
        let when = if f.day == Day::Exposed { days("x.from_day", Some("x.until_day")) } else { Asked::default() };
        let on: String = when.sql.iter().map(|s| format!(" AND {s}")).collect();
        let about = all.replace("x.detail", "x.text");
        let values: Vec<Sql> = a.values.iter().cloned().chain(when.values).chain(a.values.iter().cloned()).collect();
        q.and(format!("(EXISTS ({exposure} AND {all}{on}) OR EXISTS (SELECT 1 FROM about x WHERE x.graph = n.graph AND {about}))"), values);
    }
    if f.from.is_some() || f.to.is_some() {
        let a = match f.day {
            Day::Made => days("n.made", None),
            Day::Collected => days("n.collected", None),
            Day::Fixed => days("n.fixed", None),
            Day::Stained => days("n.stained", None),
            Day::Exposed => {
                let a = days("x.from_day", Some("x.until_day"));
                Asked { sql: vec![format!("EXISTS ({exposure} AND x.stain = 0 AND {})", a.sql.join(" AND "))], values: a.values }
            }
        };
        q.and(a.sql.join(" AND "), a.values);
    }
    for (column, v) in [("n.unit", &f.unit), ("n.box", &f.box_name), ("n.by", &f.by)] {
        if !v.trim().is_empty() {
            q.and(format!("{column} = ? COLLATE NOCASE"), [word(v.trim())]);
        }
    }
    for p in f.fields.iter().filter(|p| !p.value.trim().is_empty()) {
        // Of whichever kinds are looked for: each has its own view.
        let mut any = Asked::default();
        for kind in &f.kinds {
            let view = format!("step_{kind}");
            let known: i64 = store.db().query_row(
                "SELECT count(*) FROM pragma_table_info(?1) WHERE name = ?2 COLLATE NOCASE",
                [&view, &p.key],
                |r| r.get(0),
            )?;
            if known > 0 {
                let (sql, v) = compare(&format!("CAST(v.\"{}\" AS TEXT)", p.key.replace('"', "\"\"")), p.op, &p.value);
                any.and(format!("EXISTS (SELECT 1 FROM \"{}\" v WHERE v.id = n.id AND {sql})", view.replace('"', "\"\"")), v);
            }
        }
        q.and(if any.sql.is_empty() { "0".into() } else { format!("({})", any.sql.join(" OR ")) }, any.values);
    }
    for w in f.words.split_whitespace() {
        let like = word(anywhere(w));
        let columns = ["n.code", "n.label", "n.kind_name", "n.detail", "n.location", "g.name"];
        let own = columns.map(|c| format!("{c} LIKE ? ESCAPE '\\'")).join(" OR ");
        q.and(
            format!(
                "({own} OR EXISTS ({exposure} AND (x.text LIKE ? ESCAPE '\\' OR x.detail LIKE ? ESCAPE '\\')) \
                 OR EXISTS (SELECT 1 FROM about a WHERE a.graph = n.graph AND a.text LIKE ? ESCAPE '\\'))"
            ),
            std::iter::repeat_n(like, columns.len() + 3),
        );
    }
    let sql = format!(
        "SELECT n.graph, n.id, n.kind_name, s.well FROM nodes n JOIN graphs g ON g.id = n.graph JOIN spots s ON s.node = n.id \
         WHERE {} ORDER BY n.made DESC, n.made_at DESC, n.kind, n.code DESC, n.id, length(s.well), s.well",
        if q.sql.is_empty() { "1".into() } else { q.sql.join(" AND ") }
    );
    let mut ask = store.db().prepare(&sql)?;
    let mut rows = ask.query(params_from_iter(q.values))?;
    let mut out: Vec<Found> = vec![];
    while let Some(r) = rows.next()? {
        let id = |i: usize| -> Result<Uuid> { Ok(r.get::<_, String>(i)?.parse().unwrap_or_default()) };
        let (node, well) = (id(1)?, r.get::<_, String>(3)?);
        if out.last().is_none_or(|l| l.node != node) {
            out.push(Found { graph: id(0)?, node, kind_name: r.get(2)?, wells: vec![] });
        }
        if let Some(l) = out.last_mut().filter(|_| !well.is_empty()) {
            l.wells.push(well);
        }
    }
    Ok(out)
}

/// How many of each kind, the most first.
pub fn count(found: &[Found]) -> Vec<Count> {
    let mut out: Vec<Count> = vec![];
    for f in found {
        let i = out.iter().position(|c| c.kind_name == f.kind_name).unwrap_or_else(|| {
            out.push(Count { kind_name: f.kind_name.clone(), n: 0, wells: 0 });
            out.len() - 1
        });
        out[i].n += 1;
        out[i].wells += f.wells.len();
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.n));
    out
}

/// "6 RNA lysate, 1 24-well plate (4 wells)"
pub fn in_words(counts: &[Count]) -> String {
    let one = |c: &Count| match c.wells {
        0 => format!("{} × {}", c.n, c.kind_name),
        w => format!("{} × {} ({w} well{})", c.n, c.kind_name, if w == 1 { "" } else { "s" }),
    };
    counts.iter().map(one).collect::<Vec<_>>().join(", ")
}

/// Every condition there is in a graph (or in all): (its id, its name, as text), for lists to choose from.
pub fn conditions(store: &Store, graph: Option<Uuid>) -> Result<Vec<(String, String, String)>> {
    let mut ask = store.db().prepare(
        "SELECT condition, name, text FROM (
            SELECT x.condition, x.name, x.text, x.stain AS last FROM exposures x JOIN nodes n ON n.id = x.node WHERE ?1 = '' OR n.graph = ?1
            UNION SELECT condition, name, text, -1 FROM about WHERE ?1 = '' OR graph = ?1)
         GROUP BY condition, text ORDER BY max(last), condition, text",
    )?;
    let rows = ask.query_map([graph.map(|g| g.to_string()).unwrap_or_default()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// A search with a name, to ask again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub name: String,
    pub filter: Filter,
}

pub fn saved(store: &Store) -> Vec<Saved> {
    store.get("searches").and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Keep a search under a name (in place of the one there was); without a filter, forget it.
pub fn save(store: &Store, name: &str, filter: Option<Filter>) -> Result<()> {
    if name.trim().is_empty() {
        refuse!("Give the search a name");
    }
    let mut all = saved(store);
    all.retain(|s| !s.name.eq_ignore_ascii_case(name.trim()));
    all.extend(filter.map(|filter| Saved { name: name.trim().into(), filter }));
    all.sort_by_key(|s| s.name.to_lowercase());
    store.set("searches", &serde_json::to_string(&all)?)
}
