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

/// The ΔΔCt the fold change above was worked out from: the same conditions, a linear axis from 0.
fn ddct() -> Chart {
    Chart {
        id: "ddct".into(),
        name: "ICP27 against GAPDH".into(),
        value_name: "ΔΔCt".into(),
        bars: vec![
            bar("Mock", "ICP27", 0.0, 0.34, &[0.15, -0.38, 0.16]),
            bar("HSV-1 17syn+ MOI 0.1", "ICP27", -9.46, 0.21, &[-9.08, -9.66, -9.63]),
            bar("HSV-1 17syn+ MOI 0.1 · Acyclovir 50µM", "ICP27", -4.75, 0.29, &[-4.46, -5.01, -4.81]),
        ],
        curve: None,
        log: false,
        baseline: Some(0.0),
        error_name: "Mean ± SD of three biological replicates".into(),
        ..Default::default()
    }
}

/// Fold change and the ΔΔCt it came from belong in one figure, but they cannot be panels of one graph:
/// one counts in powers of ten from 1, the other linearly from 0 and below it. Each is drawn as its own
/// graph, lettered, under one caption.
#[test]
fn two_graphs_make_one_lettered_figure() {
    let (f, d) = (fold(), ddct());
    let mut parts = vec![
        figure::Part { letter: 'A', panels: vec![Panel { name: String::new(), bars: f.bars.iter().collect() }], look: Look::of(&f) },
        figure::Part { letter: 'B', panels: vec![Panel { name: String::new(), bars: d.bars.iter().collect() }], look: Look::of(&d) },
    ];
    let caption = "ICP27 against GAPDH, four days after infection. A, fold change. B, the ΔΔCt it was \
                   worked out from. Mean ± SD of three biological replicates, each shown.";
    let drawn = figure::compose(&mut parts, caption, 180.0, 8.0);

    assert!((drawn.width_mm - 180.0).abs() < 0.01, "two journal columns wide");
    assert!(drawn.height_mm > 40.0 && drawn.height_mm < 140.0, "{}mm tall", drawn.height_mm);
    // Each part keeps its own axis: neither is forced onto the other's.
    assert!(drawn.svg.contains("Fold change") && drawn.svg.contains("ΔΔCt"), "both value axes are named");
    // Lettered, bold, and the caption said once rather than a footnote under each part.
    assert!(drawn.svg.contains("font-weight=\"bold\" fill=\"#000000\">A<"), "A is bold");
    assert!(drawn.svg.contains(">B<"), "and B is there");
    assert_eq!(drawn.svg.matches("worked out from").count(), 1, "one caption, not one each");
    // What both parts said identically is said once: the heading above them, the note in the caption.
    // (The gene is named twice because the caption names it too, which is whoever wrote the caption's business.)
    assert!(parts.iter().all(|p| p.look.title.is_empty()), "the heading was taken off the parts");
    assert!(parts.iter().all(|p| p.look.error_name.is_empty()), "and so was the note");
    assert_eq!(drawn.svg.matches("text-anchor=\"middle\" fill=\"#000000\">ICP27").count(), 1, "one heading");
    assert_eq!(drawn.svg.matches("Mean ±").count(), 1, "the note is said once, and not twice in the caption");
    // The caption is inside the figure: a line cut off at the edge is only noticed in a manuscript.
    let last = drawn.svg.rfind("<text").map(|i| &drawn.svg[i..]).expect("a caption");
    let baseline: f64 = last.split("y=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
    assert!(baseline < drawn.height_mm * 3.7795, "the last line sits at {baseline}, past the bottom");
    // Side by side, not stacked: the second part is translated across, not down.
    let at = drawn.svg.find("translate(").expect("a part is placed");
    let next = drawn.svg[at + 1..].find("translate(").expect("and so is the other") + at + 1;
    let x_of = |i: usize| drawn.svg[i + 10..].split(',').next().unwrap().parse::<f64>().unwrap();
    assert!(x_of(at) < 1.0 && x_of(next) > 100.0, "{} then {}", x_of(at), x_of(next));

    // It rasterises, so it can be a TIFF for a journal that will take nothing else.
    let (_, w, h) = figure::raster(&drawn.svg, 300.0).expect("rasterised");
    assert!(w > 2000 && h > 400, "{w}x{h}");
    // Left where this computer puts temporary files, for anyone who wants to look at it. A figure is
    // judged by eye in the end, and an assertion cannot say whether it reads well.
    let png = figure::bytes_for("figure.png", &drawn.svg, 300.0).expect("a PNG");
    let out = std::env::temp_dir();
    std::fs::write(out.join("figure-two-part.png"), &png).unwrap();
    std::fs::write(out.join("figure-two-part.svg"), &drawn.svg).unwrap();
}

/// Where the parts say different things under them, each note goes into the caption with the letters it
/// is for, rather than being repeated under part after part.
#[test]
fn notes_are_folded_into_the_caption_by_letter() {
    let (f, mut d) = (fold(), ddct());
    let mut third = ddct();
    third.value_name = "ΔCt (against GAPDH)".into();
    d.error_name = "SD across the biological replicates".into();
    third.error_name = "SD across the biological replicates".into();
    let mut parts = vec![
        figure::Part { letter: 'A', panels: vec![Panel { name: String::new(), bars: f.bars.iter().collect() }], look: Look::of(&f) },
        figure::Part { letter: 'B', panels: vec![Panel { name: String::new(), bars: d.bars.iter().collect() }], look: Look::of(&d) },
        figure::Part {
            letter: 'C',
            panels: vec![Panel { name: String::new(), bars: third.bars.iter().collect() }],
            look: Look::of(&third),
        },
    ];
    let drawn = figure::compose(&mut parts, "A, fold change. B, ΔΔCt. C, ΔCt.", 180.0, 8.0);
    let text = &drawn.svg;

    // B and C say the same thing, so it is said once, for both of them.
    assert_eq!(text.matches("SD across the biological replicates").count(), 1, "{text}");
    assert!(text.contains("B, C, SD across"), "the letters it is for, and SD still spelled SD: {text}");
    // A says something else, so it keeps its own, carrying on from its letter in lower case.
    assert!(text.contains("A, mean ± SD of three"), "{text}");
    assert!(!text.contains("A, Mean"), "a sentence does not start again mid-caption: {text}");
    // None of it is left under a part.
    assert!(parts.iter().all(|p| p.look.error_name.is_empty()));
}
