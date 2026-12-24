//! Conditions, as LabelForge defines them (its `conditions/*.json`), and their values as text.
//!
//! The rendering follows LabelForge's `RecordRenderer`, so a condition reads the same in both.
//! labtrack adds two optional settings, which LabelForge keeps and ignores: `replaces` (applying it
//! ends the one before, e.g. the medium) and a field's `default`.

use crate::{Record, Result, error::refuse, library::Library};
use chrono::NaiveDate;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// The key a condition without fields keeps its one value under.
pub const VALUE: &str = "value";
const MAX_DEPTH: usize = 4;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Condition {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub input: String,
    #[serde(deserialize_with = "choices")]
    pub options: Vec<Choice>,
    pub allow_custom: Option<bool>,
    pub required: Option<bool>,
    pub max_length: Option<usize>,
    pub prefix: Option<String>,
    pub detail_prefix: Option<String>,
    pub fields: Vec<Field>,
    /// Where it comes in the list of conditions that can be applied. Files are read in name order, so a
    /// condition that belongs first says so.
    #[serde(default)]
    pub order: i64,
    pub format: Option<String>,
    pub detail_format: Option<String>,
    pub joiner: Option<String>,
    pub replaces: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Field {
    pub key: String,
    pub label: Option<String>,
    #[serde(rename = "type")]
    pub kind: FieldKind,
    pub placeholder: Option<String>,
    #[serde(deserialize_with = "choices")]
    pub options: Vec<Choice>,
    pub allow_custom: Option<bool>,
    pub required: bool,
    pub max_length: Option<usize>,
    pub prefix: Option<String>,
    pub detail_prefix: Option<String>,
    pub detail_label: Option<String>,
    #[serde(deserialize_with = "choices")]
    pub units: Vec<Choice>,
    pub unit_separator: String,
    pub unique: bool,
    /// `items`: the condition whose records this field holds.
    pub condition: Option<String>,
    pub min_items: usize,
    pub max_items: Option<usize>,
    pub default: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    #[default]
    Text,
    Dropdown,
    Number,
    Date,
    Items,
}

/// A known value: in JSON either `"Vehicle"` or `{ "value": "Vehicle", "short": "Veh" }`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub value: String,
    pub short: Option<String>,
}

fn choices<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<Choice>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Text(String),
        Full { value: String, short: Option<String> },
    }
    Ok(Vec::<Raw>::deserialize(d)?
        .into_iter()
        .map(|r| match r {
            Raw::Text(value) => Choice { value, short: None },
            Raw::Full { value, short } => Choice { value, short },
        })
        .collect())
}

impl Field {
    pub fn label(&self) -> &str {
        self.label.as_deref().filter(|l| !l.trim().is_empty()).unwrap_or(&self.key)
    }
    pub fn unit_key(&self) -> String {
        format!("{}_unit", self.key)
    }
    /// Can only be one of the options.
    pub fn closed(&self) -> bool {
        self.kind == FieldKind::Dropdown && self.allow_custom == Some(false)
    }

    /// This field's value as text: short for lists and labels, or in full.
    fn text(&self, rec: &Record, lib: &Library, full: bool, depth: usize) -> String {
        let v = text(rec, &self.key);
        match self.kind {
            FieldKind::Items => match self.condition.as_deref().and_then(|c| lib.condition(c)) {
                Some(child) if depth < MAX_DEPTH => {
                    let records = items(rec, &self.key);
                    let each = records.iter().map(|r| child.render_at(r, lib, full, depth + 1));
                    let each: Vec<_> = each.filter(|s| !s.is_empty()).collect();
                    each.join(child.joiner.as_deref().unwrap_or(", "))
                }
                _ => String::new(),
            },
            FieldKind::Number if !v.is_empty() => {
                let prefix = if full { self.detail_prefix.as_ref().or(self.prefix.as_ref()) } else { self.prefix.as_ref() };
                let shown = prefixed(v, prefix);
                let picked = text(rec, &self.unit_key());
                match self.units.iter().find(|u| u.value == picked).or(self.units.first()) {
                    None => shown,
                    Some(u) if full => format!("{shown} {}", u.value),
                    Some(u) => format!("{shown}{}{}", self.unit_separator, u.short.as_ref().unwrap_or(&u.value)),
                }
            }
            _ => v.to_string(),
        }
    }

    fn check(&self, rec: &Record, lib: &Library) -> Result<()> {
        let (v, label) = (text(rec, &self.key), self.label());
        if self.kind == FieldKind::Items {
            let list = items(rec, &self.key);
            if list.len() < self.min_items {
                refuse!("{label}: add at least {}", self.min_items);
            }
            if let Some(max) = self.max_items.filter(|m| list.len() > *m) {
                refuse!("{label}: at most {max}");
            }
            if let Some(child) = self.condition.as_deref().and_then(|c| lib.condition(c)) {
                for r in &list {
                    check_fields(&child.fields(), r, lib)?;
                }
            }
            return Ok(());
        }
        if v.is_empty() {
            if self.required {
                refuse!("{label} is missing");
            }
            return Ok(());
        }
        match self.kind {
            FieldKind::Number if v.parse::<f64>().is_err() => refuse!("{label}: {v:?} is not a number"),
            FieldKind::Date if v.parse::<NaiveDate>().is_err() => refuse!("{label}: {v:?} is not a date (write 2026-12-24)"),
            _ if self.closed() && !self.options.iter().any(|o| o.value == v) => refuse!("{label}: {v:?} is not one of its choices"),
            _ => Ok(()),
        }
    }
}

impl Condition {
    /// Its fields; a condition without any is shown and stored as one field.
    pub fn fields(&self) -> Vec<Field> {
        if !self.fields.is_empty() {
            return self.fields.clone();
        }
        vec![Field {
            key: VALUE.into(),
            label: Some(self.name.clone()),
            kind: match self.input.as_str() {
                "dropdown" => FieldKind::Dropdown,
                "number" => FieldKind::Number,
                _ => FieldKind::Text,
            },
            options: self.options.clone(),
            allow_custom: self.allow_custom,
            required: self.required.unwrap_or(true),
            prefix: self.prefix.clone(),
            detail_prefix: self.detail_prefix.clone(),
            detail_label: Some(String::new()),
            ..Field::default()
        }]
    }

    pub fn render(&self, rec: &Record, lib: &Library, full: bool) -> String {
        self.render_at(rec, lib, full, 0)
    }

    fn render_at(&self, rec: &Record, lib: &Library, full: bool, depth: usize) -> String {
        let fields = self.fields();
        let value = |f: &Field| f.text(rec, lib, full, depth);
        let format = if full { self.detail_format.as_ref() } else { self.format.as_ref() };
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

    /// Refuses a record with something missing or not of its kind.
    pub fn check(&self, rec: &Record, lib: &Library) -> Result<()> {
        check_fields(&self.fields(), rec, lib).map_err(|e| crate::Error::Rule(format!("{}: {e}", self.name)))
    }
}

/// The same for fields alone (a sample's).
pub fn check_fields(fields: &[Field], rec: &Record, lib: &Library) -> Result<()> {
    fields.iter().try_for_each(|f| f.check(rec, lib))
}

/// "Fixative: 4% PFA; ..." for a sample's fields.
pub fn render_fields(fields: &[Field], rec: &Record, lib: &Library) -> String {
    let c = Condition { fields: fields.to_vec(), ..Condition::default() };
    if fields.is_empty() { String::new() } else { c.render(rec, lib, true) }
}

/// Each filled-in field's name and text.
pub fn each_field(fields: &[Field], rec: &Record, lib: &Library) -> Vec<(String, String)> {
    let all = fields.iter().map(|f| (f.label().to_string(), f.text(rec, lib, true, 0)));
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
}
