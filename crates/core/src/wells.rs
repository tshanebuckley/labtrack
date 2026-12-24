//! Well names: "A1", and lists as people write them: "A1-A3, B2", "row A", "col 2", "all", "none".

use crate::{Result, error::refuse};

pub fn name(row: usize, col: usize) -> String {
    format!("{}{}", row_name(row), col + 1)
}

/// A plate row's letter.
pub fn row_name(row: usize) -> String {
    ((b'A' + (row.min(25)) as u8) as char).to_string()
}

/// Row and column (from 0) of a well name.
pub fn parse(well: &str) -> Option<(usize, usize)> {
    let mut chars = well.trim().chars();
    let row = chars.next()?.to_ascii_uppercase();
    if !row.is_ascii_uppercase() {
        return None;
    }
    let col: usize = chars.as_str().parse().ok()?;
    (col >= 1).then(|| (row as usize - 'A' as usize, col - 1))
}

pub fn all(rows: usize, cols: usize) -> Vec<String> {
    (0..rows).flat_map(|r| (0..cols).map(move |c| name(r, c))).collect()
}

/// The wells a person's text names, in plate order. A range is the block between its two corners.
pub fn list(text: &str, rows: usize, cols: usize) -> Result<Vec<String>> {
    let mut on = vec![false; rows * cols];
    for part in text.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        let low = part.to_lowercase();
        let (r, c) = if low == "all" {
            (0..rows, 0..cols)
        } else if low == "none" {
            continue;
        } else if let Some(x) = low.strip_prefix("row ") {
            match parse(&format!("{}1", x.trim())) {
                Some((r, _)) if r < rows => (r..r + 1, 0..cols),
                _ => refuse!("{part:?}: this plate has rows A to {}", (b'A' + rows as u8 - 1) as char),
            }
        } else if let Some(x) = low.strip_prefix("col ") {
            match x.trim().parse::<usize>() {
                Ok(c) if (1..=cols).contains(&c) => (0..rows, c - 1..c),
                _ => refuse!("{part:?}: this plate has columns 1 to {cols}"),
            }
        } else {
            let (a, b) = part.split_once('-').unwrap_or((part, part));
            match (parse(a), parse(b)) {
                (Some((r1, c1)), Some((r2, c2))) if r1.max(r2) < rows && c1.max(c2) < cols => {
                    (r1.min(r2)..r1.max(r2) + 1, c1.min(c2)..c1.max(c2) + 1)
                }
                (Some(_), Some(_)) => refuse!("{part:?} is not on this plate (A1 to {})", name(rows - 1, cols - 1)),
                _ => refuse!("{part:?} is not a well: write A1, A1-B3, row A, col 2, all or none"),
            }
        };
        for row in r {
            for col in c.clone() {
                on[row * cols + col] = true;
            }
        }
    }
    Ok(all(rows, cols).into_iter().zip(on).filter_map(|(w, on)| on.then_some(w)).collect())
}

/// Wells as short text: "A1-A3, B2".
pub fn short(wells: &[String]) -> String {
    let mut spots: Vec<_> = wells.iter().filter_map(|w| parse(w)).collect();
    spots.sort();
    let mut runs: Vec<((usize, usize), usize)> = vec![];
    for (r, c) in spots {
        match runs.last_mut() {
            Some(((row, _), end)) if *row == r && *end + 1 == c => *end = c,
            _ => runs.push(((r, c), c)),
        }
    }
    let text = |((r, c), end): &((usize, usize), usize)| match end == c {
        true => name(*r, *c),
        false => format!("{}-{}", name(*r, *c), name(*r, *end)),
    };
    runs.iter().map(text).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wells_as_people_write_them() {
        let l = |t| list(t, 2, 3).map(|w| w.join(" "));
        assert_eq!(l("all").unwrap(), "A1 A2 A3 B1 B2 B3");
        assert_eq!(l("a1-B2").unwrap(), "A1 A2 B1 B2");
        assert_eq!(l("row b, A3").unwrap(), "A3 B1 B2 B3");
        assert_eq!(l("col 2; A2").unwrap(), "A2 B2");
        assert_eq!(l("none").unwrap(), "");
        for bad in ["C1", "A4", "row C", "col 9", "x", "A0", "1A"] {
            assert!(l(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn wells_in_short() {
        let w: Vec<String> = ["B2", "A1", "A2", "A3", "B1", "D8"].map(String::from).into();
        assert_eq!(short(&w), "A1-A3, B1-B2, D8");
    }
}
