//! Conditions, in labdomain's vocabulary, and their values as text.
//!
//! The types are no longer declared here. `Condition`, `Field`, `FieldKind` and `Choice` come from
//! [`labdomain::forms`], which is the contract LabelForge reads too, so a condition written by one
//! program opens in the other with nothing converted. The names on disk did not change: labtrack and
//! LabelForge had already arrived at the same spelling, and the contract took theirs.
//!
//! What stays here is what labtrack does with a condition that labdomain has no business knowing:
//! rendering a record as text and refusing one that is wrong. Both need a [`Library`] to follow an
//! `items` field into the condition its records belong to, and a library is labtrack's.
//!
//! They are traits because the types are another crate's. The rendering follows LabelForge's
//! `RecordRenderer`, so a condition reads the same in both.

use crate::{Record, Result, error::refuse, library::Library};
use chrono::NaiveDate;
use serde_json::Value;

pub use labdomain::forms::{Choice, Condition, ConditionInput, ConditionKind, Field, FieldKind};

/// The key a condition without fields keeps its one value under.
pub const VALUE: &str = "value";
const MAX_DEPTH: usize = 4;

/// What labtrack asks of one field, beyond what the contract says it holds.
pub trait Asked {
    /// What to call it: what people call it, else its key.
    fn label(&self) -> String;
    /// Where the unit of a number is kept in a record.
    fn unit_key(&self) -> String;
    /// Can only be one of the options.
    fn closed(&self) -> bool;
}

impl Asked for Field {
    fn label(&self) -> String {
        match self.label.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
            Some(l) => l.to_string(),
            None => self.key.clone(),
        }
    }

    fn unit_key(&self) -> String {
        format!("{}_unit", self.key)
    }

    fn closed(&self) -> bool {
        // The contract says a dropdown takes a typed value unless the file says otherwise, so this
        // is closed only where the file said so.
        self.kind == FieldKind::Dropdown && !self.allow_custom
    }
}

/// What labtrack asks of one condition, beyond what the contract says it holds.
pub trait Asks {
    /// Its fields; a condition without any is shown and stored as one field.
    fn fields(&self) -> Vec<Field>;
    /// Its record as text: short for lists and labels, or in full.
    fn render(&self, rec: &Record, lib: &Library, full: bool) -> String;
    /// Refuses a record with something missing or not of its kind.
    fn check(&self, rec: &Record, lib: &Library) -> Result<()>;
}

impl Asks for Condition {
    fn fields(&self) -> Vec<Field> {
        if !self.fields.is_empty() {
            return self.fields.clone();
        }
        // It asks one question, described on the condition itself: `input`, `options`, `allowCustom`,
        // `required`, `prefix` and `detailPrefix` are that question. A third of a lab's conditions
        // are this shape. LabelForge does the same thing with the same settings.
        vec![Field {
            key: VALUE.into(),
            label: Some(self.name.clone()),
            kind: match self.input {
                ConditionInput::Dropdown => FieldKind::Dropdown,
                ConditionInput::Number => FieldKind::Number,
                ConditionInput::Text => FieldKind::Text,
            },
            options: self.options.clone(),
            allow_custom: self.allow_custom,
            required: self.required,
            prefix: self.prefix.clone(),
            detail_prefix: self.detail_prefix.clone(),
            detail_label: Some(String::new()),
            max_length: self.max_length,
            ..Field::default()
        }]
    }

    fn render(&self, rec: &Record, lib: &Library, full: bool) -> String {
        render_at(self, rec, lib, full, 0)
    }

    fn check(&self, rec: &Record, lib: &Library) -> Result<()> {
        check_fields(&self.fields(), rec, lib).map_err(|e| crate::Error::Rule(format!("{}: {e}", self.name)))
    }
}

/// One field's value as text: short for lists and labels, or in full.
fn field_text(f: &Field, rec: &Record, lib: &Library, full: bool, depth: usize) -> String {
    let v = text(rec, &f.key);
    match f.kind {
        FieldKind::Items => match f.condition.as_deref().and_then(|c| lib.condition(c)) {
            Some(child) if depth < MAX_DEPTH => {
                let records = items(rec, &f.key);
                let each = records.iter().map(|r| render_at(child, r, lib, full, depth + 1));
                let each: Vec<_> = each.filter(|s| !s.is_empty()).collect();
                each.join(&child.joiner)
            }
            _ => String::new(),
        },
        FieldKind::Number if !v.is_empty() => {
            let prefix = if full { f.detail_prefix.as_ref().or(f.prefix.as_ref()) } else { f.prefix.as_ref() };
            let shown = prefixed(v, prefix);
            let picked = text(rec, &f.unit_key());
            match f.units.iter().find(|u| u.value == picked).or(f.units.first()) {
                None => shown,
                Some(u) if full => format!("{shown} {}", u.value),
                Some(u) => format!("{shown}{}{}", f.unit_separator, u.briefly()),
            }
        }
        _ => v.to_string(),
    }
}

fn field_check(f: &Field, rec: &Record, lib: &Library) -> Result<()> {
    let (v, label) = (text(rec, &f.key), f.label());
    if f.kind == FieldKind::Items {
        let list = items(rec, &f.key);
        if (list.len() as u32) < f.min_items {
            refuse!("{label}: add at least {}", f.min_items);
        }
        if let Some(max) = f.max_items.filter(|m| list.len() as u32 > *m) {
            refuse!("{label}: at most {max}");
        }
        if let Some(child) = f.condition.as_deref().and_then(|c| lib.condition(c)) {
            for r in &list {
                check_fields(&child.fields(), r, lib)?;
            }
        }
        return Ok(());
    }
    if v.is_empty() {
        if f.required {
            refuse!("{label} is missing");
        }
        return Ok(());
    }
    match f.kind {
        FieldKind::Number if v.parse::<f64>().is_err() => refuse!("{label}: {v:?} is not a number"),
        FieldKind::Date if v.parse::<NaiveDate>().is_err() => refuse!("{label}: {v:?} is not a date (write 2026-12-24)"),
        _ if f.closed() && !f.options.iter().any(|o| o.value == v) => refuse!("{label}: {v:?} is not one of its choices"),
        _ => Ok(()),
    }
}

fn render_at(c: &Condition, rec: &Record, lib: &Library, full: bool, depth: usize) -> String {
    let fields = c.fields();
    let value = |f: &Field| field_text(f, rec, lib, full, depth);
    let format = if full { c.detail_format.as_ref() } else { c.format.as_ref() };
    let Some(format) = format else {
        // No format: every filled-in field, in full with its name, so that nothing is lost.
        let parts = fields.iter().map(|f| (f, value(f))).filter(|(_, v)| !v.is_empty());
        let parts: Vec<String> = parts
            .map(|(f, v)| match f.detail_label.as_deref() {
                _ if !full => v,
                None => format!("{}: {v}", f.label()),
                Some("") => v,
                Some(tag) => format!("{tag} {v}"),
            })
            .collect();
        return tidy(&parts.join(if full { "; " } else { " " }));
    };
    let mut out = String::new();
    let mut rest = format.as_str();
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find('}') else { break };
        let (key, short) = match rest[start + 1..start + len].split_once('|') {
            Some((k, "short")) => (k, true),
            Some((k, _)) => (k, false),
            None => (&rest[start + 1..start + len], false),
        };
        if let Some(f) = fields.iter().find(|f| f.key == key) {
            let v = value(f);
            let known = f.options.iter().find(|o| short && o.value == v).and_then(|o| o.short.clone());
            out.push_str(&known.unwrap_or(v));
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    tidy(&out)
}

/// The same for fields alone (a sample's).
pub fn check_fields(fields: &[Field], rec: &Record, lib: &Library) -> Result<()> {
    fields.iter().try_for_each(|f| field_check(f, rec, lib))
}

/// "Fixative: 4% PFA; ..." for a sample's fields.
pub fn render_fields(fields: &[Field], rec: &Record, lib: &Library) -> String {
    let c = Condition { fields: fields.to_vec(), ..Condition::default() };
    if fields.is_empty() { String::new() } else { c.render(rec, lib, true) }
}

/// Each filled-in field's name and text.
pub fn each_field(fields: &[Field], rec: &Record, lib: &Library) -> Vec<(String, String)> {
    let all = fields.iter().map(|f| (f.label(), field_text(f, rec, lib, true, 0)));
    all.filter(|(_, v)| !v.is_empty()).collect()
}

pub fn text<'a>(rec: &'a Record, key: &str) -> &'a str {
    rec.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

pub fn items(rec: &Record, key: &str) -> Vec<Record> {
    let list = rec.get(key).and_then(Value::as_array);
    list.map(|l| l.iter().filter_map(|v| v.as_object().cloned()).collect()).unwrap_or_default()
}

fn prefixed(v: &str, prefix: Option<&String>) -> String {
    match prefix {
        Some(p) if !v.starts_with(p.as_str()) => format!("{p}{v}"),
        _ => v.to_string(),
    }
}

/// One space at a time, and no separators left dangling by empty fields ("CD3-" is "CD3").
fn tidy(s: &str) -> String {
    let s = s.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    s.trim_matches(|c: char| c.is_whitespace() || "-|,;:/".contains(c)).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(v: Value) -> Record {
        v.as_object().unwrap().clone()
    }

    /// The lab's own condition files, read through the shared contract, print what they always did.
    ///
    /// This is the test that says the move cost nothing: the files are untouched, and every one of
    /// these strings is what labtrack printed when it declared the types itself.
    #[test]
    fn reads_like_labelforge() {
        let lib = Library::built_in();
        let show = |id: &str, v: Value, full| lib.condition(id).unwrap().render(&rec(v), &lib, full);
        let inf =
            json!({"virus": "Herpes simplex virus 1", "strain": "KOS", "moi": "0.1", "time": "3", "time_unit": "days post infection"});
        assert_eq!(show("virus_infection", inf.clone(), false), "HSV1 KOS MOI 0.1 3dpi");
        assert_eq!(show("virus_infection", inf, true), "Herpes simplex virus 1; strain KOS; MOI 0.1; 3 days post infection");
        let t = json!({"agents": [{"name": "5BVdU", "conc": "10", "conc_unit": "µM"}, {"name": "IFN-alpha", "conc": "100", "conc_unit": "U/mL"}]});
        assert_eq!(show("treatment", t, false), "5BVdU 10µM+IFN-alpha 100U/mL");
        assert_eq!(show("treatment", json!({"agents": [{"name": "DMSO"}]}), false), "DMSO");
        let s = json!({"position": "Left", "stains": [{"target": "SOX2", "dilution": "500", "host": "Rabbit", "color": "Red"}, {"target": "PAX6", "color": "Green"}]});
        assert_eq!(show("section", s.clone(), false), "L: SOX2-R|PAX6-G");
        assert_eq!(show("section", s, true), "L: SOX2 1:500 Rabbit Red|PAX6 Green");
        assert_eq!(show("cell_line", json!({"value": "H9"}), true), "H9");
    }

    #[test]
    fn says_what_is_missing() {
        let lib = Library::built_in();
        let check = |id: &str, v: Value| lib.condition(id).unwrap().check(&rec(v), &lib).unwrap_err().to_string();
        assert_eq!(check("virus_infection", json!({})), "Virus infection: Virus is missing");
        assert_eq!(check("virus_infection", json!({"virus": "Mock", "moi": "x"})), "Virus infection: MOI: \"x\" is not a number");
        assert_eq!(check("treatment", json!({})), "Treatment: Agents: add at least 1");
        assert_eq!(check("section", json!({"position": "Up"})), "Section: Position: \"Up\" is not one of its choices");
    }

    /// A condition with no fields keeps answering for itself.
    ///
    /// Three of this module's ten conditions are this shape. The settings that describe the one
    /// question live on the condition, and an earlier draft of the shared vocabulary could not hold
    /// them at all, which would have left these three unloadable.
    #[test]
    fn a_condition_with_no_fields_is_still_one_question() {
        let lib = Library::built_in();

        let line = lib.condition("cell_line").unwrap();
        let one = line.fields();
        assert_eq!(one.len(), 1, "one question, named {VALUE}");
        assert_eq!((one[0].key.as_str(), one[0].kind), (VALUE, FieldKind::Dropdown));
        assert_eq!(one[0].label(), "Cell line");
        assert!(one[0].required, "this one says it is required");
        assert!(!one[0].options.is_empty(), "its options came from the condition");

        // And one that says it is not required keeps that, rather than taking the default.
        let kind = lib.condition("cell_type").unwrap();
        assert_eq!(kind.fields()[0].kind, FieldKind::Text);
        assert!(!kind.fields()[0].required, "cell_type says required: false");
    }
}
