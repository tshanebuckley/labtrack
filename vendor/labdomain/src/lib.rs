//! labdomain: what a lab's programs mean by a slide, a tube, a stain or a storage place when they hand
//! things to one another, and how that fits in a QR code. See SPEC.md.
//!
//! ```
//! use labdomain::{Doc, Item};
//! let doc = Doc::labels("labtrack 0.3.0", "HSV-1", vec![Item { what: "slide".into(), code: "SL-0004".into(), ..Default::default() }]);
//! let codes: Vec<String> = doc.codes().unwrap(); // the text of each QR code to show
//! assert_eq!(Doc::read(&codes[0]).unwrap(), doc);
//! ```

#[cfg(feature = "github")]
pub mod data;
#[cfg(feature = "github")]
pub mod files;

/// What a program asks a person, so a form written in one is rendered by another.
pub mod forms;
#[cfg(feature = "github")]
pub mod github;
#[cfg(feature = "stand-in")]
pub mod stand_in;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The version of the vocabulary this library writes, and the highest it reads.
pub const VERSION: u32 = 1;
pub const PREFIX: &str = "LABDOMAIN1:";
/// A longer job is split into parts of at most this many characters.
pub const CODE: usize = 1800;
/// The most characters a code can have at all (QR version 40, error correction L).
pub const MAX_CODE: usize = 4296;
/// The largest document that is read, in bytes.
pub const MAX_DOC: usize = 256 * 1024;

/// What a program calls a message carrying one of these documents, when it sends it over a link that
/// names what it carries (lablink's `kind`, say). It is here, in the vocabulary all of them already
/// share, because it is the name of *this* thing: a labdomain document. A sender and a receiver that
/// both use labdomain therefore agree on it without agreeing anything with each other, and nothing in
/// labdomain knows or needs the link it travels over.
pub const LINK_KIND: &str = "labdomain.document";

/// The one field that carries the document, as [`Doc::code`]. A link's field values may be scalars
/// only, and a document is not one, so what travels is its compact code.
pub const LINK_FIELD: &str = "document";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Doc {
    pub lab: u32,
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub job: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// This part and how many there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<[u32; 2]>,
    #[serde(default)]
    pub items: Vec<Item>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub what: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(rename = "type", skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub of: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub age_days: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collected: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made: Option<String>,
    /// What it was made from, by code. Empty: nothing recorded, which is not the same as nothing.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub made_from: Vec<Source>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exposures: Vec<Exposure>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stains: Vec<Exposure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, String>,
}

/// One of the things an item was made from.
///
/// It names a code, not an id: a code is what is written on the tube and what a scan resolves, and
/// it is the only name two programs share. `well` picks one well of a plate that carries one code.
///
/// This was a line of text in `details` until labdomain 1: the codes joined with commas, and a well
/// joined to its code with a space, so `P-0001 A5` and a code containing a space read alike and
/// nothing could tell a reader which it had. LabelForge matched the name `From` out of that bag to
/// print it. Both of those are gone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    /// The code written on it: `P-0001`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    /// Which well of it, where the code is a plate's: `A5`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub well: Option<String>,
    /// How many were taken, where they are counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<u32>,
}

impl Source {
    /// What to print: the code, and the well where there is one.
    pub fn named(&self) -> String {
        match &self.well {
            Some(w) => format!("{} {w}", self.code),
            None => self.code.clone(),
        }
    }
}

/// A condition something was under, or a stain. `record` is as LabelForge stores that condition's values.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Exposure {
    pub condition: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub record: Map<String, Value>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f64>,
    #[serde(rename = "box", skip_serializing_if = "String::is_empty")]
    pub box_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub position: String,
}

/// Why a text can't be read, or a document can't be written, in words for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

fn no<T>(why: impl Into<String>) -> Result<T, Error> {
    Err(Error(why.into()))
}

/// Whether a scanned text is one of ours (it may still be damaged).
pub fn is_code(text: &str) -> bool {
    text.trim_start().starts_with(PREFIX)
}

impl Doc {
    /// A job: print a label for each of these.
    pub fn labels(from: &str, name: &str, items: Vec<Item>) -> Doc {
        Doc { lab: VERSION, kind: "labels".into(), from: from.into(), job: job_id(), name: name.into(), part: None, items }
    }

    /// This document as the text of one QR code, however long.
    pub fn code(&self) -> String {
        let json = serde_json::to_vec(self).expect("a document is JSON");
        format!("{PREFIX}{}:", base45(&miniz_oxide::deflate::compress_to_vec_zlib(&json, 10)))
    }

    /// The text of each QR code this document needs: one, or several parts of at most `CODE` characters.
    pub fn codes(&self) -> Result<Vec<String>, Error> {
        let whole = self.code();
        if whole.len() <= CODE {
            return Ok(vec![whole]);
        }
        // Fill each part as far as it goes. (Measured with the longest part numbers, so that the real ones fit.)
        let part = |items: &[Item], n: [u32; 2]| Doc { part: Some(n), items: items.to_vec(), ..self.clone() }.code();
        let mut parts: Vec<&[Item]> = vec![];
        let mut rest = self.items.as_slice();
        while !rest.is_empty() {
            let mut n = 1;
            while n < rest.len() && part(&rest[..n + 1], [99, 99]).len() <= CODE {
                n += 1;
            }
            let (now, later) = rest.split_at(n);
            if n == 1 && part(now, [99, 99]).len() > MAX_CODE {
                return no(format!("{} has more details than a QR code can hold", now[0].code));
            }
            parts.push(now);
            rest = later;
        }
        let of = parts.len() as u32;
        if of == 1 {
            return Ok(vec![whole]);
        }
        if of > 99 {
            return no("this is too much for one job: choose fewer");
        }
        Ok(parts.iter().enumerate().map(|(i, items)| part(items, [i as u32 + 1, of])).collect())
    }

    /// Read a scanned text.
    pub fn read(text: &str) -> Result<Doc, Error> {
        let Some(data) = text.trim().strip_prefix(PREFIX) else { return no("not a labdomain code") };
        let Some(data) = data.strip_suffix(':') else { return no("the code is cut off: scan it again") };
        let packed = unbase45(data).ok_or(Error("the code is damaged: scan it again".into()))?;
        let json = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&packed, MAX_DOC)
            .map_err(|_| Error("the code is damaged: scan it again".into()))?;
        let value: Value = serde_json::from_slice(&json).map_err(|e| Error(format!("the code holds something else: {e}")))?;
        match value.get("lab").and_then(Value::as_u64) {
            None => return no("the code holds something else"),
            Some(v) if v > VERSION as u64 => return no("the code was made by a newer program: update this one"),
            _ => {}
        }
        serde_json::from_value(value).map_err(|e| Error(format!("the code holds something this program can't read: {e}")))
    }
}

/// Puts the parts of a job together as they are scanned, in any order.
#[derive(Debug, Default)]
pub struct Parts {
    job: String,
    parts: BTreeMap<u32, Doc>,
}

impl Parts {
    /// Add a scanned document. The whole job once every part is there; until then, how many are and how many
    /// there will be. A part of another job starts over with that one.
    pub fn add(&mut self, doc: Doc) -> Result<Doc, (u32, u32)> {
        let Some([n, of]) = doc.part else {
            *self = Parts::default();
            return Ok(doc);
        };
        let other = self.parts.values().next().is_some_and(|p| p.part.is_some_and(|p| p[1] != of));
        if self.job != doc.job || other {
            *self = Parts { job: doc.job.clone(), parts: BTreeMap::new() };
        }
        if (1..=of).contains(&n) {
            self.parts.insert(n, doc);
        }
        if (self.parts.len() as u32) < of || self.parts.is_empty() {
            return Err((self.parts.len() as u32, of));
        }
        let mut parts = std::mem::take(self).parts.into_values();
        let mut whole = parts.next().expect("there is one");
        whole.part = None;
        whole.items.extend(parts.flat_map(|p| p.items));
        Ok(whole)
    }
}

fn job_id() -> String {
    // The random keys std gives every hash map: enough to tell two jobs apart, and no dependency.
    use std::hash::{BuildHasher, RandomState};
    let mut n = RandomState::new().hash_one(std::time::SystemTime::now());
    let mut out = String::new();
    for _ in 0..8 {
        out.push(b"0123456789abcdefghjkmnpqrstvwxyz"[(n & 31) as usize] as char);
        n >>= 5;
    }
    out
}

const ALPHABET: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

fn base45(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3 / 2 + 2);
    for pair in bytes.chunks(2) {
        let (mut n, digits) = match pair {
            [a, b] => (*a as usize * 256 + *b as usize, 3),
            _ => (pair[0] as usize, 2),
        };
        for _ in 0..digits {
            out.push(ALPHABET[n % 45] as char);
            n /= 45;
        }
    }
    out
}

fn unbase45(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<usize>> = text.bytes().map(|c| ALPHABET.iter().position(|a| *a == c)).collect();
    let mut out = vec![];
    for group in digits?.chunks(3) {
        let n = group.iter().rev().fold(0, |n, d| n * 45 + d);
        match group.len() {
            3 if n < 65536 => out.extend([(n / 256) as u8, (n % 256) as u8]),
            2 if n < 256 => out.push(n as u8),
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base45_as_in_its_rfc() {
        for (plain, text) in [("AB", "BB8"), ("Hello!!", "%69 VD92EX0"), ("base-45", "UJCLQE7W581"), ("ietf!", "QED8WEX0")] {
            assert_eq!(base45(plain.as_bytes()), text);
            assert_eq!(unbase45(text).unwrap(), plain.as_bytes());
        }
        for bad in ["GGW", ":::", "A", "ab"] {
            assert!(unbase45(bad).is_none(), "{bad}");
        }
    }
}
