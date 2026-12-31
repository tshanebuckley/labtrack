//! What a program asks a person, so that a form written in one is rendered by another.
//!
//! labtrack and LabelForge each invented this, separately and almost identically — seven settings
//! arrived at the same names in both. This is that model, in one place, as the union of the two:
//! each difference was something the other was going to want. labtrack had dates, units and nested
//! records; LabelForge had a condition that multiplies a batch, which is what printing a strip of
//! labels is.
//!
//! Every binding renders every kind. There is no list of what a reader may decline, so a form that
//! opens in one program opens in all of them.
//!
//! The types, their defaults and what they write come from `schema/forms.json` by way of
//! `tools/generate.py`, and live in `generated.rs`. What is here is what the generator deliberately
//! does not write: what a field is called, what goes before a value, the line-per-field form the
//! test vectors check, and an answer — which is a string, a number, or a list of further answers,
//! with no field list of its own to drift.

mod generated;

pub use generated::*;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What somebody filled in: the key of each field, and what they said.
pub type Answers = BTreeMap<String, Answer>;

/// One answer.
///
/// A key a program does not know is kept and handed on, so that an older program does not quietly
/// drop what a newer one recorded.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    Said(String),
    Counted(f64),
    /// `items`: a record each.
    Each(Vec<Answers>),
}

impl Field {
    /// What to call it on screen: what people call it, else the key tidied into words.
    pub fn naming(&self) -> String {
        match &self.label {
            Some(l) => l.clone(),
            None => {
                let mut words = self.key.replace(['_', '-'], " ");
                if let Some(first) = words.get_mut(0..1) {
                    first.make_ascii_uppercase();
                }
                words
            }
        }
    }

    /// What goes before a value: in full where there is room, else the short form.
    pub fn before(&self, detail: bool) -> &str {
        match detail {
            true => self.detail_prefix.as_deref().or(self.prefix.as_deref()).unwrap_or_default(),
            false => self.prefix.as_deref().unwrap_or_default(),
        }
    }
}

/// Read either way a lab's files write it, and write it back the way it came.
///
/// `"SOX2"` on its own, or `{"value": "Vehicle", "short": "Veh"}`. A bare string is how most of a
/// lab's options are written, and turning them all into objects on save would rewrite every file
/// the first time a program touched it.
impl<'de> Deserialize<'de> for Choice {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Either {
            Bare(String),
            Full { value: String, #[serde(default)] short: Option<String> },
        }
        Ok(match Either::deserialize(d)? {
            Either::Bare(value) => Choice { value, short: None },
            Either::Full { value, short } => Choice { value, short },
        })
    }
}

impl Serialize for Choice {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match &self.short {
            None => s.serialize_str(&self.value),
            Some(short) => {
                use serde::ser::SerializeStruct;
                let mut out = s.serialize_struct("Choice", 2)?;
                out.serialize_field("value", &self.value)?;
                out.serialize_field("short", short)?;
                out.end()
            }
        }
    }
}

impl Choice {
    /// What to print where there is no room for the whole of it.
    pub fn briefly(&self) -> &str {
        self.short.as_deref().unwrap_or(&self.value)
    }
}

impl Condition {
    /// What goes before its value: in full where there is room, else the short form.
    pub fn before(&self, detail: bool) -> &str {
        match detail {
            true => self.detail_prefix.as_deref().or(self.prefix.as_deref()).unwrap_or_default(),
            false => self.prefix.as_deref().unwrap_or_default(),
        }
    }

    /// Whether it asks one question of its own rather than a list of them.
    pub fn asks_one(&self) -> bool {
        self.fields.is_empty()
    }
}

impl Sheet {
    /// What every binding must say about this sheet, a line per field.
    ///
    /// The test vector: `<condition>.<key>  <kind>  <what it is called>  <before>  <before in full>
    /// <open>  <needed>`. Agreeing on the parse is not enough — two bindings can read the same file
    /// and still disagree about what a field is called or whether a dropdown takes a typed value,
    /// which is exactly how `open` went wrong here once already.
    pub fn as_lines(&self) -> String {
        let mut out = String::new();
        for c in &self.conditions {
            out.push_str(&format!("{} {} {}\n", c.id, c.name, if c.kind == ConditionKind::Set { "set" } else { "single" }));
            let dash = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
            if c.asks_one() {
                // Its one question lives on the condition itself, so there is a line for it here.
                // Without one, a third of a lab's conditions would pass through this check unexamined.
                out.push_str(&format!(
                    "  {}.(value)\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    c.id,
                    serde_json::to_string(&c.input).unwrap_or_default().trim_matches('"'),
                    c.name,
                    dash(c.before(false)),
                    dash(c.before(true)),
                    c.allow_custom,
                    c.required,
                ));
            }
            for f in &c.fields {
                out.push_str(&format!(
                    "  {}.{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    c.id,
                    f.key,
                    serde_json::to_string(&f.kind).unwrap_or_default().trim_matches('"'),
                    f.naming(),
                    dash(f.before(false)),
                    dash(f.before(true)),
                    f.allow_custom,
                    f.required,
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A field built in code and the same field read from a file mean the same thing.
    ///
    /// They did not: a derived Default gave `open` false while a file that does not mention it
    /// means true, so whether a dropdown let somebody type their own value depended on how the
    /// field had arrived. The generator now writes that Default out for the same reason.
    #[test]
    fn a_field_built_and_a_field_read_agree() {
        let built = Field { key: "buffer".into(), kind: FieldKind::Dropdown, ..Default::default() };
        let read: Field = serde_json::from_str(r#"{"key":"buffer","type":"dropdown"}"#).unwrap();
        assert_eq!(built, read);
        assert!(read.allow_custom, "a dropdown takes a typed value unless it says otherwise");
    }

    #[test]
    fn a_field_with_nothing_set_writes_almost_nothing() {
        let f = Field { key: "microscope".into(), kind: FieldKind::Text, ..Default::default() };
        let json = serde_json::to_string(&f).unwrap();
        assert_eq!(json, r#"{"key":"microscope"}"#, "what is unset is left out");
    }

    #[test]
    fn what_a_field_is_called_falls_back_to_its_key() {
        let f = Field { key: "plate_reader".into(), ..Default::default() };
        assert_eq!(f.naming(), "Plate reader");
        let named = Field { label: Some("Reader".into()), ..f.clone() };
        assert_eq!(named.naming(), "Reader");
    }

    #[test]
    fn a_prefix_in_full_falls_back_to_the_short_one() {
        let f = Field { prefix: Some("d".into()), ..Default::default() };
        assert_eq!((f.before(false), f.before(true)), ("d", "d"));
        let both = Field { detail_prefix: Some("day ".into()), ..f };
        assert_eq!((both.before(false), both.before(true)), ("d", "day "));
    }

    #[test]
    fn an_answer_a_reader_does_not_know_is_kept() {
        // A form that asks two things, filled in by a newer program that asked three.
        let newer = r#"{"microscope": "Zeiss LSM 980", "objective": 40, "stains": [{"name": "DAPI"}]}"#;
        let answers: Answers = serde_json::from_str(newer).unwrap();
        assert_eq!(answers.len(), 3);
        assert_eq!(answers["objective"], Answer::Counted(40.0));
        assert_eq!(answers["stains"], Answer::Each(vec![[("name".to_string(), Answer::Said("DAPI".into()))].into()]));
        // And it goes back out as it came in.
        let back: Answers = serde_json::from_str(&serde_json::to_string(&answers).unwrap()).unwrap();
        assert_eq!(back, answers);
    }

    #[test]
    fn a_condition_says_only_what_it_changes() {
        // `set` is the default, so a condition that multiplies a batch stays quiet about it, and one
        // that holds a single value for the whole batch is the one that has to say so.
        let plain = Condition { id: "medium".into(), name: "Medium".into(), ..Default::default() };
        assert_eq!(serde_json::to_string(&plain).unwrap(), r#"{"id":"medium","name":"Medium"}"#);
        let single = Condition { kind: ConditionKind::Single, ..plain };
        assert!(serde_json::to_string(&single).unwrap().contains(r#""kind":"single""#));
    }

    /// A condition with no fields carries its whole question at the top level.
    ///
    /// organoid_age is one, and so is every other single-value condition. An earlier draft of this
    /// vocabulary had no way to say any of it, which would have left labtrack unable to load a third
    /// of the conditions a lab already has.
    #[test]
    fn a_condition_with_no_fields_still_says_what_it_asks() {
        let age = r#"{"schemaVersion":1,"id":"organoid_age","name":"Organoid age","kind":"single",
                      "input":"number","maxLength":3,"prefix":"d","detailPrefix":"day ","default":"45"}"#;
        let c: Condition = serde_json::from_str(age).unwrap();
        assert_eq!((c.input, c.max_length, c.prefix.as_deref()), (ConditionInput::Number, Some(3), Some("d")));
        assert_eq!(c.start.as_ref().and_then(|v| v.as_str()), Some("45"));
        assert!(c.fields.is_empty(), "it asks one question, not a list of them");
        assert!(c.required, "a condition is answered unless it says otherwise");
    }

    /// A setting this version has never heard of is kept and handed back.
    ///
    /// LabelForge has always done this. The Rust binding did not: it dropped them silently, so the
    /// same file round-tripped through .NET kept a newer program's settings and through Rust lost
    /// them, with nothing to say which was right. No vector covered it, which is how it went unseen.
    #[test]
    fn a_setting_a_reader_does_not_know_is_handed_back() {
        let newer = r#"{"key":"days","type":"number","sideways":true}"#;
        let f: Field = serde_json::from_str(newer).unwrap();
        assert_eq!(f.extra.get("sideways"), Some(&serde_json::json!(true)));
        assert!(serde_json::to_string(&f).unwrap().contains("sideways"), "it goes back out as it came in");
    }
}
