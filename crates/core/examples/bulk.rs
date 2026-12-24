//! How fast it is with many samples: `cargo run --release --example bulk`.
use labtrack_core::{demo, library::Library, query::*, store::Store};
use std::time::Instant;

fn main() -> labtrack_core::Result<()> {
    let library = std::env::temp_dir().join("labtrack_bulk_library");
    let path = std::env::temp_dir().join("labtrack_bulk.db");
    let _ = std::fs::remove_file(&path);
    let mut lib = Library::built_in();
    lib.storage = demo::units();
    let mut s = Store::open(&path)?;
    let t = Instant::now();
    for _ in 0..60 {
        demo::fill(&mut s, &mut lib, &library)?;
    }
    let all = Filter { kinds: vec!["sample".into()], ..Default::default() };
    let n: usize = s.tracks().iter().map(|t| t.nodes.len()).sum();
    println!("{} graphs, {n} vessels and samples: recorded in {:?}", s.tracks().len(), t.elapsed());
    drop(s);
    let t = Instant::now();
    let s = Store::open(&path)?;
    println!("open: {:?}", t.elapsed());
    let part = |k: &str, op, v: &str| Part { key: k.into(), op, value: v.into() };
    let hsv = Having {
        condition: "virus_infection".into(),
        parts: vec![part("strain", Op::Is, "KOS"), part("moi", Op::Is, "0.1")],
        ..Default::default()
    };
    for f in [all.clone(), Filter { conditions: vec![hsv], ..all.clone() }, Filter { words: "acyclovir sox2".into(), ..all }] {
        let t = Instant::now();
        let found = find(&s, &f)?;
        println!("{} found in {:?}", found.len(), t.elapsed());
    }
    Ok(())
}
