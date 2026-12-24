//! The figure a paper gets: the same SVG the screen shows, and what it rasterises to.

use labtrack_core::figure::{self, Look, Panel};
use labtrack_core::plugin::{Bar, Chart, Point};

fn bar(group: &str, series: &str, value: f64, error: f64, points: &[f64]) -> Bar {
    Bar {
        group: group.into(),
        series: series.into(),
        value,
        error: Some(error),
        points: points.iter().map(|v| Point { value: *v, label: String::new() }).collect(),
        note: String::new(),
    }
}

fn fold() -> Chart {
    Chart {
        id: "fold".into(),
        name: "ICP27 against GAPDH".into(),
        value_name: "Fold change (2^−ΔΔCt)".into(),
        bars: vec![
            bar("Mock", "ICP27", 1.0, 0.24, &[0.9, 1.3, 0.9]),
            bar("HSV-1 17syn+ MOI 0.1", "ICP27", 702.7, 16.0, &[541.2, 809.0, 792.4]),
            bar("HSV-1 17syn+ MOI 0.1 · Acyclovir 50µM", "ICP27", 27.0, 5.35, &[21.9, 32.2, 28.1]),
        ],
        curve: None,
        log: true,
        baseline: Some(1.0),
        error_name: "Mean ± SD of three biological replicates".into(),
        ..Default::default()
    }
}

#[test]
fn a_figure_is_drawn_and_saved() {
    let chart = fold();
    let panels = vec![Panel { name: String::new(), bars: chart.bars.iter().collect() }];
    let look = Look { width_mm: Look::fits(&panels, 1), ..Look::of(&chart) };
    let svg = figure::svg(&panels, &look);
    assert!(svg.starts_with("<svg xmlns=") && svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains(&format!(r#"width="{:.2}mm""#, look.width_mm)), "the width it was given");
    // A bar, an error bar and three points for each condition, and every name in it.
    assert_eq!(svg.matches("<rect").count(), 1 + 3, "the background and three bars");
    assert_eq!(svg.matches("<circle").count(), 9, "a point for each biological replicate");
    for name in ["Mock", "Acyclovir", "ICP27 against GAPDH", "Fold change"] {
        assert!(svg.contains(name), "{name} is missing");
    }
    // Drawn in powers of ten, the ticks are decades.
    assert!(svg.contains(">1<") && svg.contains(">10<") && svg.contains(">100<"), "decade ticks");

    // The same figure as pixels, at the 300 dpi a journal asks for.
    let tiff = figure::bytes_for("figure.tiff", &svg, 300.0).unwrap();
    assert!(tiff.len() > 10_000);
    assert!(tiff.starts_with(b"II") || tiff.starts_with(b"MM"), "a TIFF");
    // It says what it was drawn at, which is what a journal checks.
    let mut read = tiff::decoder::Decoder::new(std::io::Cursor::new(&tiff)).unwrap();
    use tiff::tags::Tag;
    assert_eq!(read.get_tag_unsigned::<u16>(Tag::ResolutionUnit).unwrap(), 2, "inches");
    assert_eq!(read.get_tag(Tag::XResolution).unwrap().into_u32_vec().unwrap()[0], 300);
    let png = figure::bytes_for("figure.png", &svg, 300.0).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(figure::bytes_for("figure.svg", &svg, 300.0).unwrap(), svg.as_bytes());
    assert!(figure::bytes_for("figure.jpg", &svg, 300.0).is_err(), "only svg, tiff and png");

    // 180 mm at 300 dpi is 2126 pixels across.
    let big = figure::svg(&panels, &Look { width_mm: 180.0, ..Look::of(&chart) });
    let (_, width, _) = figure::raster(&big, 300.0).unwrap();
    assert!((2120..2135).contains(&width), "180 mm at 300 dpi is {width} pixels across");

    let out = std::env::temp_dir().join("labtrack-figure");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("fold.svg"), &svg).unwrap();
    assert!((60.0..=180.0).contains(&look.width_mm));
    std::fs::write(out.join("fold.png"), figure::bytes_for("f.png", &svg, 150.0).unwrap()).unwrap();
}

#[test]
fn conditions_can_be_split_across_panels() {
    let chart = fold();
    let panels: Vec<Panel> = chart.bars.iter().map(|b| Panel { name: b.group.clone(), bars: vec![b] }).collect();
    let svg = figure::svg(&panels, &Look { width_mm: Look::fits(&panels, 1), ..Look::of(&chart) });
    assert_eq!(svg.matches("<rect").count(), 1 + 3, "one bar in each of three panels");
    // The panels share one value axis, drawn and named once, rather than one each.
    assert_eq!(svg.matches("rotate(-90").count(), 1, "one value axis for them all");
    for name in ["Mock", "Acyclovir"] {
        assert!(svg.contains(name), "{name} names its own panel");
    }
    assert!(!figure::ticks_for(&chart).is_empty());
    let out = std::env::temp_dir().join("labtrack-figure");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("split.png"), figure::bytes_for("f.png", &svg, 150.0).unwrap()).unwrap();
}

#[test]
fn a_straight_axis_starts_at_zero() {
    let chart = Chart {
        id: "dct".into(),
        name: "ΔCt".into(),
        value_name: "ΔCt".into(),
        bars: vec![bar("Mock", "", 13.8, 0.31, &[14.0, 13.41, 13.92]), bar("HSV-1", "", 4.34, 0.42, &[4.14, 4.95, 4.39])],
        curve: None,
        log: false,
        baseline: None,
        error_name: String::new(),
        ..Default::default()
    };
    let panels = vec![Panel { name: String::new(), bars: chart.bars.iter().collect() }];
    let svg = figure::svg(&panels, &Look { width_mm: Look::fits(&panels, 1), ..Look::of(&chart) });
    assert!(svg.contains(">0<"), "a bar chart of positive values is read against zero");
    let out = std::env::temp_dir().join("labtrack-figure");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("dct.png"), figure::bytes_for("f.png", &svg, 150.0).unwrap()).unwrap();
}
