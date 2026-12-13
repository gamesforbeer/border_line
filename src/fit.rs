// --------------------------------------------------------------------------------------------------------------------
// Fitting a border to a new size by making things longer, never by scaling them. Each axis has a stretch span:
// points before it stay put, points after it move with the far edge, and points inside it spread out evenly.
// Widths, radii and ornament sizes never change; rails and frames just get longer, and the ornament refits.

use anyhow::{bail, Result};

use crate::document::{Document, Element};

/// One axis' remap: fixed before the span, spread across it, shifted after it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct AxisMap {
    from: f32,
    to: f32,
    new_to: f32,
}

impl AxisMap {
    fn new(axis: &str, span: [f32; 2], old_len: f32, new_len: f32) -> Result<Self> {
        let [from, to] = span;
        if !(new_len.is_finite() && new_len > 0.0) {
            bail!("fitted {axis} size {new_len} must be positive");
        }
        if !(0.0 <= from && from <= to && to <= old_len) {
            bail!("stretch_{axis} [{from}, {to}] must lie inside 0..{old_len} in order");
        }
        let new_to = to + (new_len - old_len);
        if new_to < from {
            bail!("{axis} size {new_len} is below the smallest this border fits, {}", min_len(span, old_len));
        }
        Ok(Self { from, to, new_to })
    }

    fn apply(&self, v: f32) -> f32 {
        if v <= self.from {
            v
        } else if v >= self.to {
            v + (self.new_to - self.to)
        } else {
            self.from + (v - self.from) * (self.new_to - self.from) / (self.to - self.from)
        }
    }
}

/// The smallest length an axis can shrink to: everything outside its stretch span.
fn min_len(span: [f32; 2], old_len: f32) -> f32 {
    old_len - (span[1] - span[0])
}

/// The smallest canvas the document can be fitted to.
pub fn min_size(doc: &Document) -> [f32; 2] {
    [min_len(doc.canvas.stretch_zone_x(), doc.canvas.width), min_len(doc.canvas.stretch_zone_y(), doc.canvas.height)]
}

/// A copy of the document refitted to a width x height canvas. The result carries its stretch spans explicitly.
pub fn fit(doc: &Document, width: f32, height: f32) -> Result<Document> {
    let mx = AxisMap::new("x", doc.canvas.stretch_zone_x(), doc.canvas.width, width)?;
    let my = AxisMap::new("y", doc.canvas.stretch_zone_y(), doc.canvas.height, height)?;
    let point = |p: [f32; 2]| [mx.apply(p[0]), my.apply(p[1])];
    let rect = |r: [f32; 4]| {
        let [x0, y0] = point([r[0], r[1]]);
        let [x1, y1] = point([r[0] + r[2], r[1] + r[3]]);
        [x0, y0, x1 - x0, y1 - y0]
    };

    let mut out = doc.clone();
    out.canvas.width = width;
    out.canvas.height = height;
    out.canvas.stretch_x = Some([mx.from, mx.new_to]);
    out.canvas.stretch_y = Some([my.from, my.new_to]);
    for (i, element) in out.elements.iter_mut().enumerate() {
        match element {
            Element::Rail(r) => r.points.iter_mut().for_each(|p| *p = point(*p)),
            Element::Frame(f) => {
                f.rect = rect(f.rect);
                if f.rect[2] < 2.0 * f.width || f.rect[3] < 2.0 * f.width {
                    let label = if f.name.is_empty() { format!("element {i}") } else { format!("frame '{}'", f.name) };
                    bail!("{label} is too small to fit {width}x{height}: its sides would overlap");
                }
            }
            Element::Knob(k) => k.center = point(k.center),
            Element::Panel(p) => p.rect = rect(p.rect),
        }
    }
    Ok(out)
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Document {
        Document::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/borders").join(name)).unwrap()
    }

    fn knob_centers(doc: &Document) -> Vec<[f32; 2]> {
        doc.elements.iter().filter_map(|e| if let Element::Knob(k) = e { Some(k.center) } else { None }).collect()
    }

    #[test]
    fn axis_map_holds_shifts_and_spreads() {
        let m = AxisMap::new("x", [100.0, 200.0], 300.0, 400.0).unwrap();
        assert_eq!(m.apply(50.0), 50.0);
        assert_eq!(m.apply(250.0), 350.0);
        assert_eq!(m.apply(150.0), 200.0);
        assert_eq!(m.apply(100.0), 100.0);
        assert_eq!(m.apply(200.0), 300.0);
    }

    #[test]
    fn widening_the_rail_panel_moves_the_right_end_and_keeps_sizes() {
        let doc = sample("s1_panel.json");
        let wide = fit(&doc, 2400.0, 150.0).unwrap();
        assert_eq!(wide.canvas.width, 2400.0);
        for (a, b) in knob_centers(&doc).iter().zip(knob_centers(&wide)) {
            let expected = if a[0] < 800.0 { a[0] } else { a[0] + 800.0 };
            assert!((b[0] - expected).abs() < 1e-3, "{a:?} -> {b:?}");
            assert_eq!(a[1], b[1]);
        }
        for (a, b) in doc.elements.iter().zip(&wide.elements) {
            match (a, b) {
                (Element::Rail(a), Element::Rail(b)) => assert_eq!(a.width, b.width),
                (Element::Knob(a), Element::Knob(b)) => assert_eq!(a.radius, b.radius),
                _ => {}
            }
        }
    }

    #[test]
    fn a_frame_gets_longer_not_thicker() {
        let doc = sample("picture_frame.json");
        let fitted = fit(&doc, 900.0, 400.0).unwrap();
        let Some(Element::Frame(f)) = fitted.elements.iter().find(|e| e.name() == "main moulding") else { panic!() };
        assert_eq!(f.rect, [12.0, 12.0, 876.0, 376.0]);
        assert_eq!(f.width, 58.0);
    }

    #[test]
    fn fitting_back_to_the_original_size_round_trips() {
        let doc = sample("picture_frame.json");
        let there = fit(&doc, 700.0, 380.0).unwrap();
        let back = fit(&there, 600.0, 460.0).unwrap();
        for (a, b) in knob_centers(&doc).iter().zip(knob_centers(&back)) {
            assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
        }
    }

    #[test]
    fn too_small_is_an_error_that_names_the_minimum() {
        let doc = sample("picture_frame.json");
        let [min_w, _] = min_size(&doc);
        assert_eq!(min_w, 180.0);
        let err = fit(&doc, 179.0, 460.0).unwrap_err().to_string();
        assert!(err.contains("180"), "{err}");
        assert!(fit(&doc, 180.0, 460.0).is_ok());
    }

    #[test]
    fn without_spans_the_middle_third_stretches() {
        let mut doc = sample("picture_frame.json");
        doc.canvas.stretch_x = None;
        doc.canvas.stretch_y = None;
        assert_eq!(min_size(&doc)[0], 400.0);
    }

    #[test]
    fn a_zero_width_span_can_grow_but_not_shrink() {
        let mut doc = sample("s1_panel.json");
        doc.canvas.stretch_x = Some([800.0, 800.0]);
        assert!(fit(&doc, 2000.0, 150.0).is_ok());
        assert!(fit(&doc, 1500.0, 150.0).is_err());
    }

    #[test]
    fn every_bundled_sample_fits_bigger_and_at_its_minimum() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/borders");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let doc = Document::load(&path).unwrap();
            let [min_w, min_h] = min_size(&doc);
            for [w, h] in [[doc.canvas.width * 1.5, doc.canvas.height * 1.25], [min_w, min_h]] {
                let fitted = fit(&doc, w, h).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                let mut images = crate::images::ImageStore::default();
                images.set_base_dir(Some(dir.clone()));
                let scene = crate::scene::Scene::build(&fitted, &mut images);
                assert!(scene.problems.is_empty(), "{} at {w}x{h}: {:?}", path.display(), scene.problems);
            }
        }
    }

    #[test]
    fn spans_outside_the_canvas_are_refused() {
        let mut doc = sample("s1_panel.json");
        doc.canvas.stretch_x = Some([900.0, 100.0]);
        assert!(fit(&doc, 2000.0, 150.0).is_err());
        assert!(fit(&sample("s1_panel.json"), 0.0, 150.0).is_err());
    }
}
