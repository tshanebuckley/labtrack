//! A table of cells as it was imported, from a spreadsheet or a text file an instrument wrote.
//!
//! Nothing here knows what the numbers mean: the cells keep the text they had, and a person says what each one is
//! (`analysis::Mark`). An instrument's file often starts with lines of its own (its name, the run's settings) and
//! has the plate further down, so the whole file is kept and shown, not a guessed part of it.

use crate::{Result, error::refuse};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Enough for a 384-well plate's export with its header; a bigger file is cut, and `cut` says so.
pub const MAX_ROWS: usize = 4000;
pub const MAX_COLS: usize = 128;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    /// The file it came from, and the worksheet where there are several.
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file: String,
    pub rows: Vec<Vec<String>>,
    /// It was larger than this and was cut.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

impl Sheet {
    pub fn cell(&self, row: usize, col: usize) -> &str {
        self.rows.get(row).and_then(|r| r.get(col)).map(String::as_str).unwrap_or_default()
    }
    /// The widest row; every row is shown this wide.
    pub fn width(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }
    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(|r| r.iter().all(|c| c.trim().is_empty()))
    }

    /// A column's letters, as a spreadsheet writes them: A, B … Z, AA.
    pub fn column_name(mut col: usize) -> String {
        let mut out = String::new();
        loop {
            out.insert(0, char::from(b'A' + (col % 26) as u8));
            if col < 26 {
                return out;
            }
            col = col / 26 - 1;
        }
    }
    /// "C7", as a person reads it off the screen.
    pub fn cell_name(row: usize, col: usize) -> String {
        format!("{}{}", Self::column_name(col), row + 1)
    }

    fn tidy(mut rows: Vec<Vec<String>>) -> Self {
        let cut = rows.len() > MAX_ROWS || rows.iter().any(|r| r.len() > MAX_COLS);
        rows.truncate(MAX_ROWS);
        for r in &mut rows {
            r.truncate(MAX_COLS);
            r.iter_mut().for_each(|c| *c = c.trim().to_string());
        }
        // Blank lines at the end say nothing.
        while rows.last().is_some_and(|r| r.iter().all(|c| c.is_empty())) {
            rows.pop();
        }
        Sheet { name: String::new(), file: String::new(), rows, cut }
    }
}

/// Every table in a file: one for a text file, one per worksheet for a spreadsheet.
pub fn read(path: &Path) -> Result<Vec<Sheet>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let extension = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let mut sheets = match extension.as_str() {
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => workbook(path)?,
        "csv" | "tsv" | "txt" | "" => vec![text(&std::fs::read(path)?, &extension)?],
        other => refuse!("labtrack doesn't read .{other} files. Export the plate as CSV or Excel"),
    };
    sheets.retain(|s| !s.is_empty());
    if sheets.is_empty() {
        refuse!("{name} has nothing in it");
    }
    for s in &mut sheets {
        s.file = name.clone();
        if s.name.is_empty() {
            s.name = name.clone();
        }
    }
    Ok(sheets)
}

/// A text file: the separator is whichever of a tab, comma or semicolon is used most in the first lines.
pub fn text(bytes: &[u8], extension: &str) -> Result<Sheet> {
    let text = match std::str::from_utf8(bytes) {
        Ok(t) => t.to_string(),
        // Instruments on Windows still write these.
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    };
    let text = text.trim_start_matches('\u{feff}');
    let head: String = text.lines().take(40).collect::<Vec<_>>().join("\n");
    let count = |c: char| head.matches(c).count();
    let separator = match extension {
        "tsv" => b'\t',
        _ => match (count('\t'), count(';'), count(',')) {
            (t, s, c) if t >= s && t >= c && t > 0 => b'\t',
            (_, s, c) if s > c => b';',
            _ => b',',
        },
    };
    // Line by line, blank lines and all, so that what is shown is what is in the file.
    Ok(Sheet::tidy(text.replace("\r\n", "\n").replace('\r', "\n").split('\n').map(|line| split(line, separator as char)).collect()))
}

/// One line into cells. A cell in quotes may hold the separator, and "" inside it is one quotation mark.
fn split(line: &str, separator: char) -> Vec<String> {
    let (mut out, mut cell, mut quoted) = (vec![], String::new(), false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == separator && !quoted => out.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    out.push(cell);
    out
}

fn workbook(path: &Path) -> Result<Vec<Sheet>> {
    use calamine::Reader;
    let mut book = calamine::open_workbook_auto(path).map_err(|e| crate::Error::Rule(format!("{e}")))?;
    let mut out = vec![];
    for name in book.sheet_names().to_vec() {
        let Ok(range) = book.worksheet_range(&name) else { continue };
        let rows = range.rows().map(|r| r.iter().map(cell_text).collect()).collect();
        out.push(Sheet { name, ..Sheet::tidy(rows) });
    }
    Ok(out)
}

fn cell_text(cell: &calamine::Data) -> String {
    use calamine::Data;
    match cell {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => {
            // 23.0 is "23"; 23.456 keeps its digits without a float's noise.
            let text = format!("{f}");
            text.trim_end_matches(".0").to_string()
        }
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(d) => d.as_datetime().map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|| d.to_string()),
        Data::DateTimeIso(s) | Data::DurationIso(s) => s.clone(),
        Data::Error(e) => format!("#{e:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_files_of_every_shape() {
        let csv = text(b"Well,Sample,Ct\nA1,Mock,21.4\nA2,Mock,21.6\n", "csv").unwrap();
        assert_eq!(csv.rows[1], ["A1", "Mock", "21.4"]);
        // An instrument's header, then the plate, with a line of its own length.
        let odd = text("Experiment: run 7\n\nWell\tTarget\tCt\nA1\tICP27\t24,5\n".as_bytes(), "txt").unwrap();
        assert_eq!((odd.rows.len(), odd.rows[0].len(), odd.cell(3, 2)), (4, 1, "24,5"));
        let quoted = text(b"Well,Note\n\"A1\",\"Mock, 2 h\"\n", "csv").unwrap();
        assert_eq!(quoted.rows[1], ["A1", "Mock, 2 h"]);
        let semi = text(b"Well;Ct\nA1;21,4\n", "csv").unwrap();
        assert_eq!(semi.rows[1], ["A1", "21,4"]);
        assert!(text(b"", "csv").unwrap().is_empty());
        // Windows-1252 from an older instrument: read, not refused.
        assert_eq!(text(b"Well,Note\nA1,20 \xb5L\n", "csv").unwrap().cell(1, 1), "20 µL");
        assert_eq!((Sheet::column_name(0), Sheet::column_name(26), Sheet::cell_name(6, 2)), ("A".into(), "AA".into(), "C7".into()));
    }
}
