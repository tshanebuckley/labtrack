//! Written by tools/generate.py from schema/forms.json. Do not edit; edit the schema.
//!
//! The hand-written half of this module is in mod.rs.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Whether each value makes its own labels, or one value covers the batch.
///
/// `set` is what multiplies a batch: six wells and four treatments is twenty-four labels. labtrack
/// had no word for this and LabelForge could not do without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ConditionKind {
    /// A list of values; every value produces its own labels.
    #[default]
    Set,
    /// One value for the whole batch.
    Single,
}

impl ConditionKind {
    pub(crate) fn is_set(&self) -> bool {
        matches!(self, ConditionKind::Set)
    }
}

/// How a condition with no fields is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ConditionInput {
    /// Typed; options are offered as suggestions.
    Text,
    /// Picked from the options; typed only if allowCustom.
    #[default]
    Dropdown,
    /// A number, printed with its prefix.
    Number,
}

impl ConditionInput {
    pub(crate) fn is_dropdown(&self) -> bool {
        matches!(self, ConditionInput::Dropdown)
    }
}

/// What a field asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    #[default]
    Text,
    Dropdown,
    Number,
    Date,
    /// Several records, each following another condition.
    Items,
}

impl FieldKind {
    pub(crate) fn is_text(&self) -> bool {
        matches!(self, FieldKind::Text)
    }
}

/// Something a lab records about what it is working with: a medium, a stain, an age.
///
/// A condition with no fields asks one question, and describes it here: `input`, `options`,
/// `allowCustom`, `maxLength`, `prefix` and `default` are that question. organoid_age is one, and
/// so is every other single-value condition, which is why they are not optional extras.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    /// The version of this condition's own shape.
    #[serde(default = "condition_schemaversion_default", skip_serializing_if = "condition_schemaversion_is_default")]
    pub schema_version: u32,
    /// What programs call it: `medium`.
    pub id: String,
    /// What people call it.
    pub name: String,
    /// A sentence for whoever fills it in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Whether each value makes its own labels.
    #[serde(default, skip_serializing_if = "ConditionKind::is_set")]
    pub kind: ConditionKind,
    /// With no fields: how the one value is answered.
    #[serde(default, skip_serializing_if = "ConditionInput::is_dropdown")]
    pub input: ConditionInput,
    /// With no fields: what there is to pick.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    /// With no fields: may a value be typed that is not among the options?
    #[serde(default = "condition_allowcustom_default", skip_serializing_if = "condition_allowcustom_is_default")]
    pub allow_custom: bool,
    /// What it starts as: a list for a set, a string for a single.
    #[serde(rename = "default")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<serde_json::Value>,
    /// With no fields: the most characters allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    /// Printed before the value on a label: `d` makes `d45`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Printed before it where there is room, as in a QR code. Unset: whatever prefix is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_prefix: Option<String>,
    /// Must it be answered? A set needs at least one value.
    #[serde(default = "condition_required_default", skip_serializing_if = "condition_required_is_default")]
    pub required: bool,
    /// What it asks. Empty: it asks the one question described above.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    /// How a record prints: `{target}-{color}`. Unset: its values joined by spaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The fuller form used in a QR code. Unset: whatever format is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_format: Option<String>,
    /// What goes between records when several print together.
    #[serde(default = "condition_joiner_default", skip_serializing_if = "condition_joiner_is_default")]
    pub joiner: String,
    /// Most values a set may hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u32>,
    /// Where it comes in the list of conditions that can be applied.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub order: i64,
    /// Applying it ends the one before, as a medium replaces a medium.
    #[serde(default, skip_serializing_if = "is_no")]
    pub replaces: bool,
    /// A setting this version has never heard of, kept so that it is handed back rather
    /// than dropped. LabelForge has always done this; a reader that drops them turns a
    /// newer program's file into a lossy round trip without saying so.
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// One question of a condition that asks several.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    /// What programs call it: `target`.
    pub key: String,
    /// What people call it. Unset: the key, tidied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// What it asks for.
    #[serde(rename = "type")]
    #[serde(default, skip_serializing_if = "FieldKind::is_text")]
    pub kind: FieldKind,
    /// The grey line under it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<String>,
    /// What there is to pick, or suggestions for a text field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<Choice>,
    /// May a value be typed that is not among the options?
    #[serde(default = "field_allowcustom_default", skip_serializing_if = "field_allowcustom_is_default")]
    pub allow_custom: bool,
    /// Must it be answered?
    #[serde(default, skip_serializing_if = "is_no")]
    pub required: bool,
    /// The most characters allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    /// Printed before the value on a label: `1:` makes `1:500`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Printed before it in a QR code. Unset: whatever prefix is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_prefix: Option<String>,
    /// How it is tagged in a QR code. Unset: its label. Empty: the value alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_label: Option<String>,
    /// What the number is in. The first is the default; the chosen one is stored under `<key>_unit`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub units: Vec<Choice>,
    /// What goes between a number and its unit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit_separator: String,
    /// Dates: how it prints on a label. A QR code always uses yyyy-MM-dd.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// Must each value differ from the others?
    #[serde(default, skip_serializing_if = "is_no")]
    pub unique: bool,
    /// `items`: the id of the condition each record follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// `items`: fewest records allowed.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub min_items: u32,
    /// `items`: most records allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u32>,
    /// What it starts as. A date may say `today`.
    #[serde(rename = "default")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// A setting this version has never heard of, kept so that it is handed back rather
    /// than dropped. LabelForge has always done this; a reader that drops them turns a
    /// newer program's file into a lossy round trip without saying so.
    #[serde(flatten, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// One of the things there is to pick.
///
/// Written either way in a lab's files: `"SOX2"` on its own, or `{"value": "Vehicle", "short": "Veh"}`
/// where a label has no room for the whole of it. It goes back out the way it came: a bare string
/// when there is no short form. Both bindings that had this already agreed on it, so the reading
/// and writing are hand-written beside the generated struct rather than derived.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Choice {
    pub value: String,
    /// For a label with no room for the whole of it.
    pub short: Option<String>,
}

/// Several conditions carried together, for one program to hand to another.
///
/// A lab keeps one condition per file; this is how a set of them travels. Its own fields are
/// labdomain's document fields, not LabelForge's, because it is a document and not a module file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    /// The version of this vocabulary. A reader refuses a higher one.
    pub lab: u32,
    /// What it carries: `conditions`.
    pub kind: String,
    /// The program that wrote it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// For people.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub conditions: Vec<Condition>,
}

/// Written out rather than derived, because `schemaVersion`, `allowCustom`, `required`, `joiner` do not start empty.
///
/// A derived `Default` would give `allowCustom` false, while a field read from a file that does
/// not mention it gets true -- so the same field would mean two things depending on whether it
/// was built or loaded. A test says so.
impl Default for Condition {
    fn default() -> Self {
        Self {
            schema_version: condition_schemaversion_default(),
            id: String::new(),
            name: String::new(),
            description: String::new(),
            kind: ConditionKind::default(),
            input: ConditionInput::default(),
            options: vec![],
            allow_custom: condition_allowcustom_default(),
            start: None,
            max_length: None,
            prefix: None,
            detail_prefix: None,
            required: condition_required_default(),
            fields: vec![],
            format: None,
            detail_format: None,
            joiner: condition_joiner_default(),
            max_items: None,
            order: 0,
            replaces: false,
            extra: BTreeMap::new(),
        }
    }
}

/// Written out rather than derived, because `allowCustom` do not start empty.
///
/// A derived `Default` would give `allowCustom` false, while a field read from a file that does
/// not mention it gets true -- so the same field would mean two things depending on whether it
/// was built or loaded. A test says so.
impl Default for Field {
    fn default() -> Self {
        Self {
            key: String::new(),
            label: None,
            kind: FieldKind::default(),
            placeholder: None,
            options: vec![],
            allow_custom: field_allowcustom_default(),
            required: false,
            max_length: None,
            prefix: None,
            detail_prefix: None,
            detail_label: None,
            units: vec![],
            unit_separator: String::new(),
            format: None,
            unique: false,
            condition: None,
            min_items: 0,
            max_items: None,
            start: None,
            extra: BTreeMap::new(),
        }
    }
}

fn condition_schemaversion_default() -> u32 {
    1
}
fn condition_schemaversion_is_default(v: &u32) -> bool {
    *v == condition_schemaversion_default()
}

fn condition_allowcustom_default() -> bool {
    true
}
fn condition_allowcustom_is_default(v: &bool) -> bool {
    *v == condition_allowcustom_default()
}

fn condition_required_default() -> bool {
    true
}
fn condition_required_is_default(v: &bool) -> bool {
    *v == condition_required_default()
}

fn condition_joiner_default() -> String {
    ", ".to_string()
}
fn condition_joiner_is_default(v: &String) -> bool {
    *v == condition_joiner_default()
}

fn field_allowcustom_default() -> bool {
    true
}
fn field_allowcustom_is_default(v: &bool) -> bool {
    *v == field_allowcustom_default()
}

fn is_no(b: &bool) -> bool {
    !*b
}
fn is_zero_u32(n: &u32) -> bool {
    *n == 0
}
fn is_zero_i64(n: &i64) -> bool {
    *n == 0
}
